# Sign in to PWQ Server

Choose a location before entering credentials. The desktop and Android apps offer the same choices.

- **PWQ Cloud** connects to `https://cloud.pwq.app`.
- **PWQ Demo** opens **Sign in to Demo Instance**. No typing or account registration is required. The desktop fetches the sample campaign and opens it in the current window. Android shows the interactive tour inside the app. For [direct browser access](https://pwq.app/demo), use `demo` for both fields.
- **Self-hosted** accepts your own HTTPS server URL at any time. You can include a port and a path such as `https://games.example.org:8443/tools/pwq`. Leave out `/api/v1`, credentials, query parameters and fragments.

## Save a server on this device

Choose **Self-hosted**, enter an optional **Server Name** above **Server URL**, then choose **Save server** or sign in directly. A successful sign-in also saves the destination. Without a name, PWQ uses the URL. Save the same URL again to change its name. Two paths on the same host can identify separate servers.

Saved destinations appear below the divider after **Self-hosted**. Select the bin on the right to remove an address and its connection history from this device. Built-in choices stay available. Signing out keeps the list.

PWQ remembers which servers you reached with a successful sign-in and the last connection time. The next sign-in starts with the most recently connected server. Saving, selecting or failing to sign in to a different server leaves that default unchanged. The demo tour and browser-only links do not create native sessions. A login saved by an older app can appear without a date until it reconnects.

The list stays on this device and contains no passwords or tokens. Desktop uses this history for [update compatibility checks](../guide/settings.md).

## Where to sign in

- **Desktop** — Select **? → Sign in** at the top right or open **Settings → Connected Devices → PWQ Server**. Signing in alone keeps your campaigns local. Only a workspace owner can [publish a campaign](desktop.md).
- **Android** — Open the left drawer, then **PWQ Server → Connect to server**. Choose a workspace after signing in. Local Sync pairing stays separate.
- **Browser** — Open your server’s address. The sign-in page shows the identity providers configured by the operator. This example has Google, Discord, Facebook and a single sign-on provider enabled.

[![PWQ Server sign-in with username and password, four configured providers, QR login and a registration link](../images/hybrid-signin.png)](../images/hybrid-signin.png)

To open the [classic sign-in page](../images/browser-signin.png), visit `/?classic=1` on your server.

## Try the demo

In a browser, open the [demo](deploy.md#optional-lantern-coast-demo) at `/demo` and use `demo` for both fields. [Follow the clues in the screenshot tour](../gallery.md#follow-the-clues-in-a-browser).

In the app, a full-width banner reads **Connected to Demo. Local campaign temporarily disabled.** It uses the active D20 colour on desktop and Original Gold on Android. Your regular campaigns, sessions, notebook and knowledge stay outside the demo. You can edit the sample transcript, explore the graph and try the notebook. Capture and account settings are unavailable. Choose **Sign out** in the desktop banner or **Close demo** on Android to return to your local workspace.

The demo resets on each hour and half hour. Edits stay in your temporary copy. They never update the server or another visitor’s copy. Only use synthetic examples. If the desktop cannot load a snapshot, check that the [demo deployment](deploy.md) includes the native endpoint.

## Username and password

Enter your username and password and choose **Sign in**. To create an account, choose **Sign up** below the other sign-in methods. Enter a username and a new password of 12–512 bytes and select **Create account**. On an invitation-only server, open the invitation URL first. The form reads the invitation from the link. If the server [allows open registration](deploy.md#registration-policy), you can sign up without a link and start without a workspace. Create a workspace or use **Join workspace** after signing in.

### Sign in from an invitation

Open the [invitation link](collaboration.md#invite-someone) in your browser. When you create an account, the link supplies the code automatically and reserves it for that account. You still choose whether to join. Declining leaves your account intact. If you close the tab, open the same link and sign in with that account before expiry.

Choose a configured provider only if you previously linked that identity to your PWQ account. PWQ keeps the pending invitation in the original tab during the provider redirect. If the identity is unlinked, return to password sign-in. Registration uses a username and password.

For **QR login**, scan with the signed-in PWQ phone app using the same scanner as desktop sign-in. Compare the displayed code and approve on your phone within two minutes. Then review the invitation in the browser. Phone approval signs you in without accepting the invitation. The delegated session ends after at most 12 hours or when the approving device expires or is revoked. Use password or linked-provider sign-in for account administration and character management.

### Native credentials

Native sign-in exchanges the password for a revocable device credential. The desktop uses the OS keyring and Android protects its cache using Android Keystore. The existing device token option remains available.

## Appearance and preferences

If your server offers paid plans, see [Plan and usage](plans.md) for allowances, comparisons and subscription management.

The hybrid browser keeps the active page in the address bar. Refresh or bookmark `/campaigns`, `/sessions`, `/notebook`, `/journal`, `/board`, `/graph`, `/timeline`, `/transfer`, `/settings` or `/preferences`. The demo uses the same navigation under its own path, for example `/demo/graph`. Back and Forward switch views in place.

Links identify a page. They grant no access and contain no campaign or session IDs. In the same tab, PWQ looks up the last workspace and session in the current account's permitted catalogue. Another visitor sees their own available data. Save edits before reloading. Classic mode keeps its original landing page.

After signing in, select your initials at the top right and choose **Preferences**, or press **P** outside a text field. Choose **General**, **Theme**, **Hotkeys** or **Playback**, then **Save** to keep changes.

[![Preferences with the four tabs and General settings for language, sharing, editing and accessibility](../images/hybrid-preferences.png)](../images/hybrid-preferences.png)

If you see only a default sharing dialog, remove `?classic=1` from the address. Older server images, including `0.6.6`, only shipped the classic interface. Check the [server image](deploy.md#choose-an-image) if you still see the dialog.

The browser stores interface and transcript zoom on this device. The demo keeps its changes in the current tab until reset.

The signed-in profile can carry the following choices between clients.

- **Desktop, browser and Android** share the theme, light or dark appearance, high contrast and colour vision palette. Android can display a custom palette created on another device.
- **Desktop and browser** also share language, edit submission keys, larger classification controls, confidence display, reduced motion and playback skip intervals from 1 to 300 seconds.
- **Browser hotkeys** travel with the account between browsers. Desktop shortcuts remain independent.

Use **Left** and **Right** to move between focused Preferences tabs. **Home** and **End** select the first and last tabs. In a dropdown, type the start of a choice or use the arrow keys. **Enter** selects it. **Escape** or **Tab** closes the list without changing the value.

Under **Theme**, select Light or Dark directly on its preview. A check marks the selected appearance. Choose **Custom** to change a swatch with the browser colour picker or enter a six-digit hex value. The previews update as you edit. High contrast overrides the theme colours. **Cancel** discards the draft.

Under **Hotkeys**, edit either binding or clear it to remove the shortcut. Each key can have one action. The browser recognises single letters and digits, `Space`, `ArrowLeft`, `ArrowRight`, `ArrowUp` and `ArrowDown`. Shortcuts pause while typing, in dialogs and in Preferences. An action must be available on the current page.

On Sessions, move between speaker turns with the arrow keys. S and A open the speaker or actor editor for the leading visible turn, or the turn selected with the arrows. Shared edits use the existing review flow. In the demo and offline these keys edit a single entry. C followed by a number selects In Character, Out of Character, Narration, Rules, Table Talk or Unclassified in that order. The number row and numpad both work.

Saved shortcuts stay assigned, including intentional blanks. If S already opens Session tools, move that binding to H before assigning S to Speaker.

| Action | Default key |
| --- | --- |
| Play or pause | Space |
| Skip back or forward | Left or Right |
| Session tools | H |
| Next or previous visible speaker turn | Down or Up |
| Change speaker or actor | S or A |
| Classify a turn | C then 1–6 within one second |
| Find on the current page | F |
| Review | Q |
| Sessions, Notebook, Knowledge, Foundry | 1, 2, 3, 4 respectively |
| Board, Graph, Timeline in Knowledge | B, G, T respectively |
| Preferences | P |

Refresh by returning to the browser tab or opening Preferences. Desktop checks when signing in and periodically while connected. Android refreshes on connection and when opening Settings. If a save conflicts with another device, reopen Preferences to check the latest values. Signing out restores the device appearance. Capture sources, file paths, device pairing and zoom stay local.

## Account menu

Choose your initials at the top right of the desktop app or browser library.

- **Profile** changes your display name and avatar initials. Your username stays the same.
- **[Preferences](#appearance-and-preferences)** includes the default audience for [new server documents](collaboration.md#choose-where-to-save). Existing documents keep their current audience.
- **Security** opens account settings in the browser. Sign in there independently if needed. Use your current password to update or clear your contact email. A [verified address](#verify-your-recovery-email) lets you recover your password if your server supports email. Keep using your username to sign in.
- **Sign out** asks for confirmation in the app or browser you are using.

PWQ issues a revocable device token valid for up to 180 days. Browser sessions last up to 12 hours. Opening the app reuses a valid credential without extending its expiry. If the server rejects it, sign in again. Losing a campaign permission or going offline leaves the login intact.

### Manage signed-in devices

Choose **Security → Devices** from the avatar menu in the browser library. Search by device name or a short reference shown in the device list. Start with `#` to match only references. For example, `#a1234567` finds every device with that reference. The search runs in your browser.

Check when each connection was created, when it expires and which phone approved a QR login. Device names are supplied by their creators, and short references can repeat. Choose **Revoke**, check the details and confirm to sign out one login. Revoking a phone also ends QR logins it approved. To sign out only the desktop, revoke its QR login directly.

To keep only the current browser session, choose **Sign out other devices** and enter the current account password. This ends other browser sessions, device tokens, related playback grants and pending sign-in codes for this account across all its workspaces. It leaves linked providers and the password unchanged. If you suspect someone else knows the password, change it and review the linked providers. Revocation prevents further server reads but cannot erase previously downloaded files or offline copies.

### Check account activity

Choose **Security → Account activity** in the server browser. You can review your last 50 successful account events across all workspaces. This includes browser, password, QR and provider sign-ins, device grants and revocations, linked provider changes, password changes and operator recovery. QR approval and redemption are separate steps.

The list shows the action and time in your local time zone. It omits IP addresses, device names, provider identities, codes and credentials. It starts when a server upgrades to this version. It excludes failed attempts and older activity. Each new event replaces the oldest once the history fills. Workspace owners cannot read another account’s history.

If you see an unfamiliar event, check your devices and linked providers. Revoke access and change your password from a trusted browser.

### Change a password

Open the server library in a browser and choose **Security → Change password**. Enter the current password and a different new one (12 to 512 UTF-8 bytes). This signs you out of every browser and revokes every device token, including QR logins. Sign in again on your devices. Linked providers stay linked. Review them under **Sign in to the app** and unlink any you no longer use.

### Verify your recovery email

On a server with an [SMTP relay](deploy.md#optional-smtp-relay), sign in to the default browser interface and choose **Security → Contact email**. Enter your email address and current password, then choose **Save**. Choose **Send verification code**, paste the code from your email and choose **Verify email**. Saving any address clears its previous verification and outstanding codes. Verify existing addresses after upgrading.

If you forget your password, choose **Forgot password?** on the browser sign-in page. Enter your username. The page always shows the same confirmation. Only users with a verified address can receive a reset code. If you have already requested one, choose **I have a code**. Enter the emailed code and a new password twice. This signs every device out. Your authenticator and linked providers remain enabled.

Codes expire after 15 minutes and work once. Allow two minutes before requesting another code. Use only your usual server address. A PWQ email never asks you to send a code to anyone.

### Protect password sign-ins

If your operator [enables authenticators](deploy.md#optional-authenticator-key), choose **Security → Authenticator** in the default browser interface. Enter your password and choose **Download setup file** on a trusted computer without shared downloads. Import the setup key manually into a time-based authenticator app. Keep the eight single-use recovery codes in a safe place separate from your password, then delete the download. **The file contains the authenticator secret.** If the download fails, start setup again. Only the latest setup can be confirmed.

Enter your password and a fresh six-digit code within ten minutes to enable protection. This signs out your other devices. Each subsequent password sign-in in the browser, desktop and Android app requires a fresh code or one unused recovery code. Wait for a new code if you just used the current one. Linked providers enforce their own sign-in policies. QR sign-in uses approval from an existing authorised device.

To change authenticators or replace recovery codes, disable the current authenticator with your password and a fresh code, then enrol again. Disabling it also signs out other devices. If you lose access to your authenticator and all recovery codes, contact your server operator. An email password reset cannot remove an authenticator.

### Recover a self-hosted account

If you cannot use a verified email and any required second factor, contact your server operator. Verify the requester's identity separately before recovery. Changing the initial admin environment variable does not reset an existing account.

As the operator, stop every server replica and keep PostgreSQL running. Use the matching server release with the existing database settings. Prepare the replacement password in a private, single-line file outside the checkout with mode 0600. Use a password manager or secret manager. Do not put the password in arguments or shell history. For example, for the `admin` account in [Compose](deploy.md) run the following commands.

```sh
docker compose stop server
docker compose run --rm -T --no-deps server --reset-password admin < /secure/recovery-password
docker compose up -d server
```

For a native installation use `quill_server --reset-password admin < /secure/recovery-password`. This command requires database access and reads only redirected input. It revokes all devices, removes linked sign-in providers and authenticators, discards all recovery codes and clears the account’s email verification. It never creates an account or grants new roles. Transfer the replacement securely, remove the temporary file, then have the user change their password, verify their address, re-enable their authenticator and relink trusted providers. Review workspace members, pending invitations and worker credentials separately after suspected compromise.

## Sign in with a browser

1. The first time, sign in to your server's browser library with your password. Open **Security** and choose **Link** beside the provider. Complete the provider's consent flow in that tab. Only link an identity you control.
2. In PWQ choose **Sign in with browser**. Select an enabled provider in the system browser and authorise access.
3. Return to the app after the browser confirms sign-in. If the request expired or the system stopped the app, start again. Use the same device and browser for the whole attempt.

Each identity is linked by its provider and stable subject. A matching name or email never grants membership. **Unlink** stops future sign-ins through that provider. Revoke existing devices separately under **Security → Devices**. Changing the issuer, client ID or public origin requires unlinking and linking again.

The app opens a temporary listener on `127.0.0.1` using a free OS-assigned port. The identity provider returns to the fixed HTTPS callback on the server. PWQ Server then returns a one-use code to the app on the loopback interface. Only that app has the verifier needed to redeem it. The browser attempt lasts five minutes and the final code expires after 60 seconds. No inbound firewall rule is needed.

## Sign in to a desktop with Android

1. Sign in on your phone and select a workspace. On the computer choose the same server and select **Sign in with QR code**.
2. On the phone open **PWQ Server → Scan desktop sign-in QR**. Scan only a code displayed by your own desktop.
3. Check the server and compare the eight characters on both screens. Choose **Authorise** on the phone. The request expires after two minutes.

The QR contains a request ID and a server address. The phone sends approval only to its saved server. The desktop receives a separate credential for the phone account's workspaces. Revoking the approving device also revokes its delegated desktops. A delegated desktop cannot approve another device. This is separate from **Pair Device**, which shares a desktop archive over Local Sync.

## Configure providers

If you configured a base path, include it before `/api/v1` in each callback below. For example, use `https://quill.example.org/tools/pwq/api/v1/oauth/callback/discord`.

Password and QR sign-in work without a provider. On a secure browser connection, each configured provider appears below the password form. The server checks for a valid public HTTPS origin and nonblank client ID and secret for each provider. **Single sign-on** also requires an HTTPS issuer. A SAML broker uses that same button. For browser sign-in set `PWQ_PUBLIC_ORIGIN` to the externally reachable HTTPS origin. Register a confidential web client with each provider. Give it the exact callback below, substituting your hostname. Never register the app's random loopback port with an external provider.

| Provider | Variables | Redirect URI |
| --- | --- | --- |
| [Discord](https://docs.discord.com/developers/topics/oauth2) | `PWQ_DISCORD_CLIENT_ID`, `PWQ_DISCORD_CLIENT_SECRET` | `https://quill.example.org/api/v1/oauth/callback/discord` |
| [Google](https://developers.google.com/identity/openid-connect/openid-connect) | `PWQ_GOOGLE_CLIENT_ID`, `PWQ_GOOGLE_CLIENT_SECRET` | `https://quill.example.org/api/v1/oauth/callback/google` |
| [Facebook](https://developers.facebook.com/docs/facebook-login/guides/advanced/manual-flow/) | `PWQ_FACEBOOK_CLIENT_ID`, `PWQ_FACEBOOK_CLIENT_SECRET` | `https://quill.example.org/api/v1/oauth/callback/facebook` |
| OpenID Connect | `PWQ_OIDC_ISSUER`, `PWQ_OIDC_CLIENT_ID`, `PWQ_OIDC_CLIENT_SECRET` | `https://quill.example.org/api/v1/oauth/callback/oidc` |

Keep each secret in the server's private environment. With Compose, edit the private `.env` and recreate the server. Only configured providers appear. For the planned cloud service, configure the three social providers and leave the custom issuer unset. Self-hosters can enable any combination. Keep authentication query strings, cookies and headers out of access logs.

### OpenID Connect

For [Authelia](https://www.authelia.com/integration/openid-connect/introduction/), [Authentik](https://docs.goauthentik.io/add-secure-apps/providers/oauth2/) or another compatible provider, enable authorization code flow, PKCE S256, the `openid` scope and a signed ID token. Configure a confidential client with client secret basic or post authentication. Use the issuer exactly as it appears in the discovery document, including its path and trailing slash if present.

Register PWQ as the sole audience for its ID tokens. The server checks the issuer, audience, authorized party when present, timestamps, nonce and signature before using the subject or group claims. Use RS256 for broad compatibility. PWQ also accepts RS384, RS512, PS256, PS384, PS512, ES256, ES384 and Ed25519 via EdDSA when the issuer advertises them. Publish a unique matching signing key in the issuer’s HTTPS key set. PWQ fetches the current keys on each code exchange, so key rotation requires no server restart.

```dotenv
PWQ_PUBLIC_ORIGIN=https://quill.example.org
PWQ_OIDC_ISSUER=https://identity.example.org/application/o/quill/
PWQ_OIDC_CLIENT_ID=quill
PWQ_OIDC_CLIENT_SECRET=replace-with-the-private-provider-secret
```

PWQ Server needs HTTPS access to discovery, signing keys and the token endpoint. The user's browser must reach the authorisation endpoint. Test with a disposable account before inviting players.

### SAML through an identity broker

PWQ speaks OpenID Connect directly. For SAML 2.0, configure a broker such as Authentik between PWQ and your organisation's identity provider.

1. Create a [SAML source in Authentik](https://docs.goauthentik.io/users-sources/sources/protocols/saml/). Register the broker's entity ID and assertion consumer service URL at the upstream identity provider.
2. Configure the upstream sign-in URL, signing certificate and persistent user identifier at the broker. Verify signed assertions, the intended audience and recipient there. Test a broker login.
3. Create an OpenID Connect application for PWQ in the broker. Bind the intended users and source to its authentication flow. Use the PWQ HTTPS redirect URI above.
4. Set the three OIDC variables to the broker's values and link **Single sign-on** in PWQ Server Settings. Multiple upstream sources can share this one issuer.

PWQ does not accept raw SAML assertions. A broker can supply verified group claims for owner review.

### Suggest roles from single sign-on

Optionally configure your custom OIDC issuer to include a `groups` array of strings in its signed ID token with the `openid` scope. This does not affect Discord, Facebook or Google. Use the workspace UUID from **Workspace settings → Workspace usage** and exact, case-sensitive group names. For example, use this single-line value in the private server environment.

```dotenv
PWQ_OIDC_ROLE_HINTS={"00000000-0000-4000-8000-000000000001":{"map-editors":"editor","readers":"viewer"}}
```

Replace the example UUID and group names. Use identical settings on each replica. Restart the servers. Leave the value empty to disable suggestions. Use only `viewer`, `player` and `editor`. Remove old `gm` mappings before restarting. An unsupported role in `PWQ_OIDC_ROLE_HINTS` prevents startup.

The campaign owner is the sole PWQ GM. Invitations, direct role changes and group suggestions cannot assign GM rights. To change the GM, [transfer the campaign](collaboration.md#leave-a-campaign).

1. An existing member links their identity and signs in to the app through **Single sign-on**. PWQ checks the signed identity token for that linked account. Missing, malformed or conflicting group claims produce no suggestion.
2. The workspace owner opens or reloads **Workspace settings → Members** and selects **Review SSO** beside the member. The proposal expires with the signed token or after ten minutes, whichever comes first. Unlinking, a new provider sign-in or a manual role change invalidates an older proposal. Group names from tokens are neither stored nor shown to the owner.
3. Check the proposed role and member scope. **Save role** applies the change and records it in workspace activity. Dismissing the dialog leaves access unchanged.

This workflow never creates an account, accepts an invitation or grants access automatically. Approved roles persist until changed manually. Leaving an external group does not end password sessions, revoke device tokens or remove membership. Revoke workspace access directly when offboarding a member. Continuous group enforcement would require a separate process for deprovisioning and refreshing permissions across all sign-in methods.


## Configuring a distribution

Desktop and Android embed `crates/quill_sync/login-locations.json` when built. Edit this file before compiling to change the presets. Each entry needs a unique display name, an HTTPS URL and a kind. The first entry is the default until the first successful server connection. The apps append **Self-hosted** automatically. Use an empty array for a self-hosted-only build.

```json
[
  { "name": "Campaign server", "kind": "server", "url": "https://games.example.org/pwq" },
  { "name": "Public tour", "kind": "demo", "url": "https://example.org/demo" }
]
```

A `demo` entry targets a PWQ tour with the read-only snapshot endpoint. Its exact URL also selects the demo flow when typed into the desktop self-hosted field. A `browser` entry opens its page in the system browser without passing app credentials. A `server` entry uses the native sign-in form. Test changes with `cargo test -p quill_sync --features server-client signin::`. Invalid configuration leaves only **Self-hosted**.

The native apps preserve a server path when appending `/api/v1` and keep saved logins separate for each base URL. Path segments may contain ASCII letters, digits, dots, underscores, hyphens and tildes. Set [`PWQ_BASE_PATH`](deploy.md#hosting-under-a-subpath) on the server and preserve the prefix in the proxy, including WebSocket upgrades. Keep `PWQ_PUBLIC_ORIGIN` as the HTTPS origin alone.
