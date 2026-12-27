//! OIDC authorization code flow for Google and configured issuers.
//! Reuse the bounded, HTTPS-only transport and one-use browser state.
use super::*;
use jsonwebtoken::{
    Algorithm, DecodingKey, Validation, decode, decode_header, get_current_timestamp,
    jwk::{
        AlgorithmParameters, EllipticCurve, Jwk, JwkSet, KeyAlgorithm, KeyOperations, PublicKeyUse,
    },
};
use subtle::ConstantTimeEq;

#[derive(Deserialize)]
struct Discovery {
    issuer: String,
    authorization_endpoint: String,
    token_endpoint: String,
    jwks_uri: String,
    id_token_signing_alg_values_supported: Vec<String>,
    token_endpoint_auth_methods_supported: Option<Vec<String>>,
}

#[derive(Deserialize)]
struct Tokens {
    id_token: String,
    access_token: String,
    token_type: String,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Audience {
    Single(String),
    Multiple(Vec<String>),
}

#[derive(Deserialize)]
struct Claims {
    iss: String,
    sub: String,
    aud: Audience,
    azp: Option<String>,
    iat: u64,
    exp: i64,
    nbf: Option<u64>,
    nonce: String,
    #[serde(default)]
    groups: Value,
}

fn endpoint(value: &str) -> ApiResult<Url> {
    let url = Url::parse(value).map_err(|_| INVALID)?;
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
    {
        return Err(INVALID);
    }
    Ok(url)
}

impl Provider {
    async fn discover(&self, client: &reqwest::Client) -> ApiResult<Discovery> {
        let url = format!(
            "{}/.well-known/openid-configuration",
            self.issuer.trim_end_matches('/')
        );
        let metadata: Discovery = read_json(client.get(url)).await?;
        if metadata.issuer != self.issuer {
            return Err(UNAUTH);
        }
        Ok(metadata)
    }

    pub(super) async fn authorization_endpoint(&self) -> ApiResult<Url> {
        endpoint(&self.discover(&http()?).await?.authorization_endpoint)
    }

    pub(super) async fn openid(
        &self,
        code: &str,
        verifier: &str,
        state: &str,
    ) -> ApiResult<(String, Value, i64)> {
        let client = http()?;
        let discovery = self.discover(&client).await?;
        let keys = endpoint(&discovery.jwks_uri)?;
        let mut request = client
            .post(endpoint(&discovery.token_endpoint)?)
            .header("Accept", "application/json");
        let mut fields = vec![
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", &self.redirect),
            ("code_verifier", verifier),
        ];
        let methods = discovery.token_endpoint_auth_methods_supported.as_deref();
        if methods.is_none_or(|m| m.iter().any(|v| v == "client_secret_basic")) {
            // RFC 6749 §2.3.1 encodes the two credentials before HTTP Basic.
            let encode =
                |s: &str| url::form_urlencoded::byte_serialize(s.as_bytes()).collect::<String>();
            request = request.basic_auth(encode(&self.client), Some(encode(&self.secret)));
        } else if methods.is_some_and(|m| m.iter().any(|v| v == "client_secret_post")) {
            fields.extend([
                ("client_id", self.client.as_str()),
                ("client_secret", self.secret.as_str()),
            ]);
        } else {
            return Err(INVALID);
        }
        let tokens: Tokens = read_json(request.form(&fields)).await?;
        if tokens.access_token.is_empty() || tokens.token_type.is_empty() {
            return Err(UNAUTH);
        }
        // Fetch the issuer's current keys for each exchange, including after rotation.
        let jwks: JwkSet = read_json(client.get(keys)).await?;
        let claims = self.verify(&tokens.id_token, &discovery, &jwks, state)?;
        Ok((claims.sub, claims.groups, claims.exp))
    }

    fn verify(
        &self,
        token: &str,
        discovery: &Discovery,
        jwks: &JwkSet,
        state: &str,
    ) -> ApiResult<Claims> {
        // The unverified header can only select among keys and algorithms
        // published by the configured issuer. Never follow header-supplied URLs.
        let header = decode_header(token).map_err(|_| UNAUTH)?;
        let valid_type = header.typ.as_deref().is_none_or(|typ| {
            ["jwt", "application/jwt", "jose", "application/jose"]
                .iter()
                .any(|allowed| typ.eq_ignore_ascii_case(allowed))
        });
        if !valid_type
            || header.crit.is_some()
            || header.enc.is_some()
            || header.zip.is_some()
            || !discovery
                .id_token_signing_alg_values_supported
                .iter()
                .any(|s| s.parse::<Algorithm>() == Ok(header.alg))
        {
            return Err(UNAUTH);
        }
        let mut candidates = jwks
            .keys
            .iter()
            .filter(|key| matches_key(key, header.kid.as_deref(), header.alg));
        let jwk = candidates.next().ok_or(UNAUTH)?;
        if candidates.next().is_some() {
            return Err(UNAUTH);
        }
        let key = DecodingKey::from_jwk(jwk).map_err(|_| UNAUTH)?;
        let mut validation = Validation::new(header.alg);
        validation.set_issuer(&[&self.issuer]);
        validation.set_audience(&[&self.client]);
        validation.set_required_spec_claims(&["iss", "aud", "sub", "exp"]);
        validation.validate_nbf = true;
        validation.leeway = 0;
        let claims = decode::<Claims>(token, &key, &validation)
            .map_err(|_| UNAUTH)?
            .claims;
        // PWQ trusts only its own client ID. JWT audience membership alone
        // also accepts a token issued for other, untrusted applications.
        let audience = match &claims.aud {
            Audience::Single(aud) => aud,
            Audience::Multiple(list) if list.len() == 1 => &list[0],
            _ => return Err(UNAUTH),
        };
        let now = get_current_timestamp();
        if claims.iss != self.issuer
            || audience != &self.client
            || claims.azp.as_ref().is_some_and(|id| id != &self.client)
            || claims.iat > now + 60
            || claims.exp <= now as i64
            || claims.nbf.is_some_and(|t| t > now)
            || !bool::from(claims.nonce.as_bytes().ct_eq(nonce(state).as_bytes()))
        {
            return Err(UNAUTH);
        }
        Ok(claims)
    }
}

fn matches_key(key: &Jwk, kid: Option<&str>, alg: Algorithm) -> bool {
    let common = &key.common;
    if kid.is_some_and(|id| common.key_id.as_deref() != Some(id))
        || common
            .public_key_use
            .as_ref()
            .is_some_and(|usage| *usage != PublicKeyUse::Signature)
        || common
            .key_operations
            .as_ref()
            .is_some_and(|ops| !ops.contains(&KeyOperations::Verify))
        || common
            .key_algorithm
            .as_ref()
            .is_some_and(|a| *a != KeyAlgorithm::from(alg))
    {
        return false;
    }
    use Algorithm::*;
    match (&key.algorithm, alg) {
        (AlgorithmParameters::RSA(_), RS256 | RS384 | RS512 | PS256 | PS384 | PS512) => true,
        (AlgorithmParameters::EllipticCurve(ec), ES256) => ec.curve == EllipticCurve::P256,
        (AlgorithmParameters::EllipticCurve(ec), ES384) => ec.curve == EllipticCurve::P384,
        (AlgorithmParameters::OctetKeyPair(ed), EdDSA) => ed.curve == EllipticCurve::Ed25519,
        _ => false,
    }
}
