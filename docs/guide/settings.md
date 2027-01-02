# Desktop settings

Use the cog in the top bar. Save the draft to keep your choices. Keychain actions, connected device changes and starting or stopping the MCP listener take effect immediately.

Choose **About** at the bottom left to check the version, Git revision when available and [open-source licences](../reference/acknowledgements.md). Close the popout or press Escape to return to your draft.

| Tab | Where to look |
| --- | --- |
| General | [Campaigns and transcript folder](campaigns.md), editor submission, language, units and accessibility |
| Theme | Appearance switch, preset palettes and custom colours |
| Hotkeys | [Keyboard bindings and conflicts](shortcuts.md) |
| Audio | Devices, playback skips, ZIP format and local Whisper model |
| Discord | [Ignored speakers and unidentified speech](record.md) |
| Assistant | [Provider, model, scope and tools](../assistant/overview.md), [local model ports](../assistant/local.md) and [MCP](../assistant/mcp.md) |
| Connected Devices | [Pair an Android reader, stop sharing or revoke access](local-sync.md) · [Link a campaign to PWQ Server](../server/desktop.md) |

## Updates

Under **General → Updates**, **Check now** looks for a newer stable desktop release on GitHub. Official desktop archives enable **Check GitHub daily at launch** by default. Disable it and save to stop future automatic checks. Local and distribution builds default to manual checks. When built from a Git checkout with tags, PWQ skips stable releases already included in that checkout, even if Cargo reports an older version. Each check requests public release metadata from GitHub over HTTPS. GitHub sees the connection address and an application identifier. No campaign, server address or account details are sent.

When you choose **Download & Install**, PWQ checks your active server and every [saved server](../server/signin.md#save-a-server-on-this-device) with a last connection time. PWQ requests each server’s public `compatibility.json` at its saved address, including any subpath. Routine release checks do not contact those servers.

- **Incompatible with this update** means the server does not support the API this version needs. Updating may prevent reconnection until that server is upgraded.
- **Server unreachable** means PWQ could not contact that server. **Could not verify compatibility** means the public file was missing or unreadable.
- Choose **Install anyway** to proceed even if your current server is affected, or **Cancel** to stay on this version. PWQ repeats the checks and asks again if a new warning appears.
- **Clear server history** forgets past connections and their dates while keeping saved destinations and the active connection. To remove a custom address too, use its bin in the sign-in menu.

Finish any recording, import or Rewhisper job first. When PWQ finds a newer release, choose **Download & Install** and leave Settings open. The progress bar tracks the download of the archive for your OS and CPU. It reaches 100% after PWQ verifies the size and SHA-256 against [GitHub’s asset metadata](https://docs.github.com/en/rest/releases/assets). PWQ then checks the unpacked application before saving settings and restarting. Closing Settings cancels the pending installation, even if you reopen it. The digest checks the bytes against GitHub’s copy. It does not independently authenticate the publisher.

The download uses temporary memory-backed storage. PWQ stages the replacement beside the installed application so it needs write access to that folder and enough disk space for a second copy. On macOS it checks the bundle identifier, signature and version. For a signed installation, the app and its microphone helper must each meet their previous signing requirements and retain the Apple team where applicable. If switching signing identities deliberately, install the verified replacement manually. An ad hoc installation can update to a signed version.

Keep the original package layout on Linux and Windows. For a package manager installation or a read-only folder, update through the package manager or install a [release](https://github.com/vechs/power-word-quill/releases) manually. Keep personal files outside the application folder.

## Audio and transcription

Both devices initially follow the system defaults. The output selector changes playback inside Power Word Quill. Change Discord’s output in Discord itself. A campaign’s [in-person array](table.md) has its own input choice.

[![Audio device, ZIP mix format and playback settings](../images/audio.png)](../images/audio.png)

Choose [Live, Deferred or Hybrid](record.md#choose-when-to-transcribe). Keep acceleration on **Auto** unless you need to test a specific compiled backend. [Probe the available devices](../platforms/probes.md).

### Session templates

Open **Capture ▾ → Session templates** and enter a name. Choose **Save** to copy your saved desktop Audio settings, or **Customise…** to choose a different setup for this campaign. Use **Edit** beside an existing template to update it.

The template editor has the same device, processing, transcription mode, acceleration and model controls as Audio settings. **Save template** changes only this campaign’s template. Editing the active template clears its temporary override. Choose **Use template** to apply the new values. Cancel returns to the list without changing the template.

Each template keeps the input and playback devices, input processing, transcription mode, Whisper and Rewhisper models, acceleration and ZIP mix format. The ZIP mix format is saved with new recordings. Applying a different template leaves existing recordings unchanged. Templates stay in this computer’s preferences under the current campaign. They exclude permissions, sharing choices, credentials, roster and vault.

Choose **Use template** to apply a saved setup. If a device is unavailable, reconnect it or explicitly choose **Use system defaults for missing devices**. That choice keeps the saved template intact. Check the input in [Sound Check](record.md#sound-check). A calibrated table still uses its own array. Select a source as usual when ready to record.

The Capture menu shows the active template name. **Reset**, switching campaigns, saving Settings or quitting restores the desktop defaults. To delete a saved template, choose **Remove** and confirm with **Delete**.

### Whisper models

**Whisper model** handles initial transcription, including Deferred. **Rewhisper model** handles individual entries, batches and the second pass in Hybrid. It defaults to **Use primary model**. To keep live capture light, try Small for the first pass and a larger model for review.

[Audio settings with Live, Deferred and Hybrid modes, separate Whisper and Rewhisper model selectors and file pickers (archived 0.6.6 view)](https://github.com/vechs/power-word-quill/blob/a55b253b249b16adca64dc5d656671114303d1af/docs/images/whisper-models.png)

| Preset | whisper.cpp weights | Download (rounded up) |
| --- | --- | ---: |
| Small (bundled) | `small.en-q5_1` | 191 MB |
| Medium | `medium.en-q5_0` | 540 MB |
| Turbo | `large-v3-turbo-q5_0` | 575 MB |
| Large | `large-v3-q5_0` | 1,082 MB |

The sizes refer to files. Memory use depends on the model and acceleration backend. PWQ decodes in English, including with the multilingual Turbo and Large weights. The interface language is independent of transcription.

- Selecting a preset marked **Download** contacts [Hugging Face](https://huggingface.co/ggerganov/whisper.cpp) for that file. No recording or transcript is sent. Click **×** during the download to cancel. PWQ checks the size and SHA-256 before making the model available to both selectors. Completed downloads stay in the device’s local app data under `power-word-quill/models`, even if you cancel the settings draft.
- **Choose file…** accepts your own whisper.cpp GGML model. Hover over the filename for its full path. Click **×** to restore the dropdown. The original file stays on disk.
- Click **Save changes** to keep your choices. To install offline, [bundle additional models at build time](../development/build.md#bundle-extra-whisper-models-for-offline-use).

### Input processing

Microphone and Discord have separate sensitivity controls. Start at 100% and raise sensitivity for quiet voices or lower it for background sounds. **RMS** shows the approximate level that opens the speech detector in dBFS. Earshot can also recognise softer speech. Try the high-pass filter for low rumble, the noise gate for steady background noise, automatic gain for uneven levels or normalization for quiet passages. Microphone echo suppression uses the Discord track. These filters are off by default. They affect transcription input and leave the recordings intact. If clipping warnings appear, lower the input level at the source.

**Reduce quiet noise** softens quiet sections of the audio sent to Whisper. Choose **Gentle** to preserve softer voices, **Standard** for the original noise gate or **Strong** for louder background sounds. Strong settings can also soften speech. Existing enabled noise gates keep **Standard**. Use **Try microphone settings…** after a [Sound Check](record.md#sound-check) test to compare these options on the same sample before changing your saved settings.

**Settings → Audio → ZIP mix format** sets the portable mix format for new sessions. The default is AIFF on macOS and MP3 elsewhere. Power Word Quill generates the mix during ZIP export, independently of playback volume. If encoding is unavailable, the ZIP includes a WAV mix. Export needs temporary disk space on the destination volume. macOS bundles FFmpeg. Linux and Windows use the FFmpeg installation described below.

## Language and accessibility

In **Settings → General → Localization**, choose English, Deutsch, Français, Español, 简体中文, 日本語 or 한국어 and save. The language changes interface labels, tooltips and common messages locally. Campaign content, imported reference excerpts and recordings keep their original language. Speech recognition still expects English. The bundled model is `small.en` and the decoder requests English even with a custom model.

Under **Accessibility → Colour vision**, try **Deuteranopia**, **Tritanopia**, **Protanopia** or **Monochrome**. Choose whichever makes the symbols and colours easiest to distinguish. These presets adapt [classification tabs](editing.md#classify-dialogue) and highlights. Your overall theme stays in place. **Standard** keeps the original palette and compact layout.

[![General settings with colour vision, classification colours, swatches and zoom](../images/accessibility.png)](../images/accessibility.png)

The same symbol appears on the tag and beside its name. The numbered sticky notes match the picker, the transcript and the Highlights panel. Each line shows up to three markers in reading order and a count for any others. Hover over a marker to read its colour name and passage. A plain note icon means the highlight follows the theme. All modes underline highlighted passages.

The numbers identify the original colour choices even if the display colours differ. For example, [`colour:5`](search.md#filters) and `colour:purple` find the same highlights. Switching presets leaves stored colours and saved searches intact.

Enable [**Show confidence**](review.md#inspect-confidence) to inspect uncertain words and their recorded alternatives. Use **Accessibility** in the same tab for high contrast in light or dark mode, reduced motion and persistent notices. Use **−** and **+** to preview transcript and Review Queue text at 75% to 200% in 5% steps. Save to keep the size or cancel to restore it. The system's reduced motion preference at launch also applies. Disabling high contrast restores your chosen theme.

Use **Interface text zoom** to enlarge menus, buttons, labels, reading panes and tooltips from 100% to 130%. Narrow windows switch workspace tabs to icons, with their names on hover. The transcript has its own text size. Native window controls, map positions and waveform coordinates stay fixed.

Enable **Larger classification buttons** to give each of the six transcript tabs a 24 × 24 pixel target. PWQ reserves extra room for the controls on every speech row. Long paragraphs keep the same tab height. You can also use the classification name menu or the [classification shortcut](shortcuts.md).

The six translations are AI drafts. To improve one, edit its UTF-8 JSON file in [crates/quill/locales](https://github.com/vechs/power-word-quill/tree/main/crates/quill/locales). Change only the values. Preserve the English keys and all placeholders. Named placeholders such as `{speaker}` can move within the sentence. Keep anonymous `{}` placeholders in order. Missing strings fall back to English. Run `cargo test --locked -p power-word-quill i18n` and rebuild to see changes.

[Deepwater light mode with number 7 on the blue passage, its sticky note and the selected swatch (archived 0.6.6 view)](https://github.com/vechs/power-word-quill/blob/a55b253b249b16adca64dc5d656671114303d1af/docs/images/colour-vision.png)

## Appearance and window controls

The toolbar places the campaign picker and its attached edit pencil between Settings and the light/dark switch, followed by Capture. The edit pencil is disabled until a campaign is selected. **Follow live** beside Review Queue starts on. A broadcast icon means the view follows new speech. Turn it off to read older entries without stopping capture. The switch shows a plain thumb while off.

Open **Settings → Theme**. The toolbar switch and appearance buttons put **Light** on the left and **Dark** (the default) on the right. Choose an appearance and a colour card to preview the whole window. **Save changes** remembers both choices on this device. **Cancel** restores the previous appearance. The sun or moon switch beside the campaign changes modes immediately within the same theme.

Choose **Custom** beside **Solarized** and **Everforest** to edit **Background**, **Text**, **D20** and **Quill**. Enter six HEX digits with or without a leading `#` (for example, `#91DFBA`). Each complete colour updates the preview. **Light** and **Dark** each have four independent values. **Reset** restores just the displayed mode. Saving checks both modes and takes you to any invalid field.

[![Themes. Preview a palette in light or dark mode, or define custom colours.](../images/themes.png)](../images/themes.png)

The app uses these colours to build a palette of 15 roles, including surfaces, borders, selection and highlights. The D20 and quill colours also supply the primary and secondary accents. The logo keeps the exact colours you choose for those two parts. The app adjusts surfaces and text for readability, so some displayed colours may differ from the values you enter.

The eleven original themes are **Original Gold** (the default), **Moonmint**, **Gilded Grove**, **Frost Rune**, **Starweaver**, **Phoenix Down**, **Verdant Seal**, **Royal Script**, **Dragonblood**, **Deepwater** and **Iron Gall**. There are also light and dark variations inspired by [Catppuccin](https://catppuccin.com/palette/), [Dracula](https://draculatheme.com/spec), [Gruvbox](https://github.com/morhetz/gruvbox), [Tokyo Night](https://github.com/folke/tokyonight.nvim), [Solarized](https://ethanschoonover.com/solarized/) and [Everforest](https://github.com/sainnhe/everforest). Small text and controls use contrast-adjusted colours. The launcher keeps the gold icon. The 48 px Raven appears inside the Assistant panel.

Drag the top strip beside the window controls to move the window. Double-clicking that strip uses your desktop’s window behaviour. The toolbar beneath it stays interactive. macOS keeps its native traffic lights. Windows has minimize, maximize or restore, and close controls on the right. On Wayland, the app requests client-side decorations, follows the desktop's button layout when available and leaves tiled edges to the compositor. Right-click the top strip on Windows or Wayland for the system menu where supported.
