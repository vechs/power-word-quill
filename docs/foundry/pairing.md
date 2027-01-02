# Install and pair the connector

If your campaign supplies a managed relay, [start with its preset](#use-a-shared-campaign-relay). To run your own, use the [relay guide](relay.md). Registration still belongs to the current world and account.

Start with the [public relay URL](relay.md) from the host, for example `https://relay.example.org`. The GM also needs that world’s secret. Each player generates their own campaign token.

## Install the module

```text
https://github.com/vechs/power-word-quill-connector/releases/latest/download/module.json
```

In [Foundry Setup](https://foundryvtt.com/article/modules/) open **Add-on Modules → Install Module** and paste the [stable GitHub manifest](https://github.com/vechs/power-word-quill-connector/releases/latest/download/module.json) into **Manifest URL**. Foundry downloads the ZIP for that exact version. For subsequent updates, use Foundry’s update button. The installed manifest keeps the same update address across releases.

If you installed the old `0.1` release manually, install once using the GitHub URL above to enable update checks. Use your own HTTPS relay address when pairing players. GitHub hosts the installer only.

**Upgrading from v0.2.3 or earlier.** Version 0.2.4 changes the module ID, installation directory and settings namespace to `power-word-quill-connector`. Disable the previous module in each world, install the new ID using the manifest above and enable it. The GM needs to set the relay URL and key again. Players should re-enter their existing campaign tokens and check their event filters. Each browser profile needs pairing once. Existing desktop campaign registrations and relay protocol 1 remain compatible.

## Connect the table

1. Enable **PW: Quill (Connector)** in the world.
2. The active GM opens **Configure Settings → PW: Quill (Connector) → Configure relay**, enters the public HTTPS relay URL and GM key and selects **Save and connect**. Leave that Foundry session open. The module automatically updates the relay as players register, leave, join or rotate tokens.
3. Each non-GM player opens **Campaign settings → Virtual tabletop → Register FoundryVTT** in Power Word Quill, enters the same public relay URL and copies their generated token. In their Foundry account they use **Configure Settings → PW: Quill (Connector) → Configure relay** to verify the prefilled relay URL and enter the token, then **Save and connect**. No GM approval or separate relay allowlist is needed.
4. Start a Power Word Quill transcript and select **Connect Foundry**. Keep the player's Foundry tab open. New eligible events appear while subscribed. There is no historical replay. One player publisher and one desktop subscription are allowed per registered account.
5. To revoke registration use **Disconnect and forget** from the player’s module settings. To rotate a player key, generate a replacement in Power Word Quill and register it in Foundry. The relay closes old subscriptions. GM logout or loss of the GM socket clears only that world's registrations from relay memory until its GM reconnects.

### Use a shared campaign relay

Open the linked campaign while signed in on desktop. Choose **Campaign settings → Virtual tabletop → Register FoundryVTT**. When a server preset is available, the form fills an empty address and shows the Foundry world. For an existing registration at a different address, **Use campaign relay** generates a new local token. Verify the world and relay with your GM.

Players can choose **Copy player setup**, **Use registration**, then save the campaign. In the updated connector paste into **Player token or PWQ setup** and confirm. Only use a setup copied from your own account. It contains your private token. Never share it. PWQ checks the preset again before copying, and the module verifies the world and GM-configured relay before accepting it. On an older connector use **Copy desktop token** and pair manually.

This only shares the relay address and world. The server does not receive the player token or grant Foundry access. Turning off preset sharing hides the setup from other members. To revoke an existing registration use the connector or relay.

**To record as GM**, use a matching module and relay with GM event support. The active full GM can open **Configure relay**, paste their own PWQ campaign token into **GM desktop key**, tick **Relay public events to my recorder** and select **Save and connect**. A previously paired GM desktop can keep its saved key. Keep the GM relay key separate. Leave **Allow desktop library** off if you only need events. Start a transcript and select **Connect Foundry** in PWQ. To stop offering the feed, untick the recorder option and save.

**Returning to a world.** The active GM reconnects and syncs the roster automatically. Registered players can sign in first and wait for the GM. Once connected, a player sees **Connected · waiting for the recorder** until they select **Connect Foundry** in Power Word Quill. Audio recording alone never starts the event feed.

The module saves connections in hidden Foundry client settings per world, user and role. **Saved in this browser** means the key field can stay blank. A saved key only goes to the previously confirmed HTTPS address. To change addresses, supply a new key. Changing profiles, clearing site data or leaving private browsing may require pairing again.

Use **trusted, separate browser profiles**. Browser storage is readable by scripts on that Foundry origin, including third-party modules and anyone with local access to the browser profile. Never use an untrusted module or shared GM browser profile. Changing a world secret requires changing the config, restarting the relay and replacing the GM browser key.

## Enable the desktop library

Install compatible builds of the desktop app, module and relay with protocol 2 support. Earlier event-only builds cannot serve the library. The relay handles readable world content, including GM-only text when a GM connects. Use a trusted relay and keep the paired browser open.

1. In **Campaign settings → Virtual tabletop → Register FoundryVTT** or **Edit FoundryVTT**, enter the trusted relay address, use **Copy desktop token** and save the campaign.
2. Open the module’s **Configure relay** in the matching Foundry account. Players use the same campaign token as event capture. The active full GM pastes their own desktop token into **GM desktop key**. Keep the world’s relay secret separate and never paste it into PWQ.
3. Enable **Allow desktop library** and choose **Save and connect**. Open **Foundry → Connect** in PWQ. Check the displayed account before opening any private documents.
4. To revoke browser access, clear **Allow desktop library** and choose **Save and connect**. Remove the GM desktop key or rotate the player token if it has been exposed.

[Browse, link or publish documents](index.md#browse-the-world)

## Check the connection

Open **Configure relay** in the corresponding Foundry profile. These messages describe different stages of sign-in.

| Status | Next step |
| --- | --- |
| Waiting for the active GM | The active GM must enter this world with their saved connection. A second GM stays idle while another GM is active. |
| Connected · syncing player registrations | Keep this GM tab open. Players can pair themselves without approval. |
| Connected · waiting for the recorder | Start the transcript and choose **Connect Foundry** in the desktop app. |
| Connected · recorder subscribed | Send a public message with the chat filter enabled in both places to check delivery. |
| Registration has changed | Check the campaign and re-enter its current player token. Automatic login stops when the stored token no longer matches the player verifier. |

If this browser still asks for a key, check that the site address, profile, world, account and role match the original pairing. **Disconnect and forget** clears that local connection. On a player account it also removes the server-side verifier. To stop receiving events for a single recording, use **Disconnect Foundry** in Power Word Quill instead.

[Troubleshoot authentication](operations.md) · [Choose which events to record](events.md)
