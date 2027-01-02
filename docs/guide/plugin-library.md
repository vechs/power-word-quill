# Plugin library

Use a checklist or reading marker on your own device without signing in. The [plugin library](https://vechs.github.io/power-word-quill/plugins/) lists official and community entries. Install from the app so PWQ can validate the package and keep it available offline.

## Install and manage

1. On desktop open the avatar menu, including **?** when signed out. On Android open the main menu. Choose **Plugin library**.
2. Choose **Install** beside the entry. The bundled catalogue includes **Table checklist**, **Story prompts** and a community example called **Reading marker**. Use **Open** to try one.
3. Save any form fields on this device. A plugin may also put a shortcut in the main navigation, Knowledge or the avatar menu.
4. Use the refresh icon to check the hosted catalogue over HTTPS. Choose **Update** explicitly for an installed package. A failed refresh leaves the last usable copy in place.
5. **Disable** hides its pages and retains settings. **Remove** deletes its local settings after confirmation.

Local settings belong to this app installation and may be visible to another person using the same device profile. Never enter passwords, tokens or other secrets. Local plugins have no access to transcripts, campaigns, account sessions or the network. The library does not synchronise form values. Browser sessions use the operator's [server plugins](../server/plugins.md).

## Try a local tool

[![Plugin library on macOS showing installed tools and a community entry](../images/plugin-library.png)](../images/plugin-library.png)

[![Android Plugin library showing the publisher and Install button beside each tool](../images/android-plugins.png)](../images/android-plugins.png)

Open **Table checklist** to keep a list beside your campaign. Tick an item, leave the workspace and open it again on this device. A different plugin can use a short dialog instead of taking over the workspace.

[![Table checklist displayed in a dedicated workspace](../images/plugin-workspace.png)](../images/plugin-workspace.png)

[![Story prompts opens a compact dialog over the Journal](../images/plugin-modal.png)](../images/plugin-modal.png)

## Submit a plugin

Follow the [author and submission guide](../development/plugin-library.md). Operators can separately [configure server plugins](../server/plugins.md). Installing a checklist on your laptop does not change the server or another player’s menu.
