//! Preserve the existing PWQ bucket, path-style addressing and AWS settings.
use super::*;
use opendal::{
    layers::{RetryLayer, TimeoutLayer},
    services::S3,
};

fn flag(name: &str) -> ApiResult<bool> {
    match env::var(name) {
        Err(env::VarError::NotPresent) => Ok(false),
        Ok(value) => match value.to_ascii_lowercase().as_str() {
            "true" | "yes" | "1" | "on" => Ok(true),
            "false" | "no" | "0" | "off" => Ok(false),
            _ => Err(unavailable()),
        },
        _ => Err(unavailable()),
    }
}

fn endpoint(value: &str, allow_http: bool) -> ApiResult<url::Url> {
    let url = url::Url::parse(value).map_err(|_| unavailable())?;
    if !(url.scheme() == "https" || (allow_http && url.scheme() == "http"))
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(unavailable());
    }
    Ok(url)
}

pub(super) fn open(bucket: &str) -> ApiResult<Operator> {
    if matches!(bucket, "" | "." | "..")
        || !bucket
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_'))
    {
        return Err(unavailable());
    }
    opendal::install_default();
    let mut config = S3::default().bucket(bucket).default_region("us-east-1");
    if let Ok(region) = env::var("AWS_REGION").or_else(|_| env::var("AWS_DEFAULT_REGION")) {
        config = config.region(&region);
    }
    for name in [
        "AWS_ENDPOINT_URL_S3",
        "AWS_ENDPOINT_URL",
        "AWS_ENDPOINT",
        "AWS_S3_ENDPOINT",
    ] {
        if let Some(value) = env::var_os(name) {
            let url = endpoint(
                value.to_str().ok_or_else(unavailable)?,
                flag("AWS_ALLOW_HTTP")?,
            )?;
            config = config.endpoint(url.as_str());
            break;
        }
    }
    if flag("AWS_VIRTUAL_HOSTED_STYLE_REQUEST")? {
        config = config.enable_virtual_host_style();
    }
    if flag("AWS_REQUEST_PAYER")? {
        config = config.enable_request_payer();
    }
    // Do not silently fall through to a host role with incomplete static credentials.
    match (
        env::var("AWS_ACCESS_KEY_ID"),
        env::var("AWS_SECRET_ACCESS_KEY"),
    ) {
        (Ok(id), Ok(secret)) if !id.is_empty() && !secret.is_empty() => {
            config = config.access_key_id(&id).secret_access_key(&secret);
            if let Ok(token) = env::var("AWS_SESSION_TOKEN").or_else(|_| env::var("AWS_TOKEN")) {
                config = config.session_token(&token);
            }
        }
        (Err(env::VarError::NotPresent), Err(env::VarError::NotPresent)) => {}
        _ => return Err(unavailable()),
    }
    if let Ok(mode) = env::var("AWS_SERVER_SIDE_ENCRYPTION") {
        config = match mode.as_str() {
            "AES256" => config.server_side_encryption_with_s3_key(),
            "aws:kms" | "aws:kms:dsse" => {
                let mut kms = config.server_side_encryption(&mode);
                if let Ok(id) = env::var("AWS_SSE_KMS_KEY_ID") {
                    kms = kms.server_side_encryption_aws_kms_key_id(&id);
                }
                if env::var_os("AWS_SSE_BUCKET_KEY_ENABLED").is_some() {
                    kms = kms.server_side_encryption_bucket_key_enabled(flag(
                        "AWS_SSE_BUCKET_KEY_ENABLED",
                    )?);
                }
                kms
            }
            "sse-c" => {
                use base64::{Engine, engine::general_purpose::STANDARD};
                let value = env::var("AWS_SSE_CUSTOMER_KEY_BASE64").map_err(|_| unavailable())?;
                let bytes = STANDARD.decode(value).map_err(|_| unavailable())?;
                if bytes.len() != 32 {
                    return Err(unavailable());
                }
                config.server_side_encryption_with_customer_key("AES256", &bytes)
            }
            _ => return Err(unavailable()),
        };
    }
    // Keep uploads, temporary credentials and encryption headers on the
    // configured origin. Operators must use the regional endpoint directly.
    let client = reqwest_s3::Client::builder()
        .redirect(reqwest_s3::redirect::Policy::none())
        .timeout(CHUNK_TIMEOUT)
        .build()
        .map_err(|_| unavailable())?;
    let transport = opendal_http_transport_reqwest::ReqwestTransport::new(client);
    let context = opendal_core::OperationContext::new()
        .with_http_transport(opendal_core::HttpTransporter::new(transport));
    Ok(Operator::new(config)
        .map_err(|_| unavailable())?
        .with_context(context)
        .layer(RetryLayer::new().with_jitter().with_max_times(3))
        .layer(
            TimeoutLayer::new()
                .with_timeout(CHUNK_TIMEOUT)
                .with_io_timeout(CHUNK_TIMEOUT),
        ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoints_require_https_unless_http_is_explicitly_enabled() {
        assert!(endpoint("https://storage.example.org", false).is_ok());
        assert!(endpoint("http://127.0.0.1:9000", false).is_err());
        assert!(endpoint("http://127.0.0.1:9000", true).is_ok());
        for invalid in [
            "file:///tmp",
            "https://user:password@storage.example.org/",
            "https://storage.example.org/?token=test",
            "https://storage.example.org/#fragment",
        ] {
            assert!(endpoint(invalid, true).is_err());
        }
    }

    #[test]
    fn invalid_buckets_never_select_local_storage() {
        for bucket in ["", "..", "a/b", "bucket?query", "bucket#fragment"] {
            assert!(open(bucket).is_err());
        }
    }
}
