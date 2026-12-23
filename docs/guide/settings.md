# Desktop settings

Use the cog in the top bar. Save the draft to keep your choices. Keychain actions and starting or stopping the MCP listener take effect immediately.

| Tab | Where to look |
| --- | --- |
| General | [Campaigns and transcript folder](campaigns.md), editor submission, language, units and accessibility |
| Theme | Appearance switch, preset palettes and custom colours |
| Hotkeys | [Keyboard bindings and conflicts](shortcuts.md) |
| Audio | Devices, playback skips, ZIP format and local Whisper model |
| Discord | [Ignored speakers and unidentified speech](record.md) |
| Assistant | [Provider, model, scope and tools](../assistant/overview.md), [local model ports](../assistant/local.md) and [MCP](../assistant/mcp.md) |

## Audio and transcription

Both devices initially follow the system defaults. The output selector changes playback inside Power Word Quill. Change Discord’s output in Discord itself. A campaign’s [in-person array](table.md) has its own input choice.

Use the bundled English model or choose a compatible Whisper model file. The interface language is independent of transcription. Keep acceleration on **Auto** unless you need to test a specific compiled backend. [Probe the available devices](../platforms/probes.md).

Choose [Live, Deferred or Hybrid](record.md#choose-when-to-transcribe). The optional **Rewhisper model** file applies to single-entry and batch Rewhisper, including Hybrid’s second pass. Leave it blank to reuse the primary model. A larger compatible model is optional and can increase memory use and processing time.

Microphone and Discord have separate sensitivity controls. Start at 100% and raise sensitivity for quiet voices or lower it for background sounds. Try the high-pass filter for low rumble, the noise gate for steady background noise, automatic gain for uneven levels or normalization for quiet passages. Microphone echo suppression uses the Discord track. These filters are off by default. They affect transcription input and leave the recordings intact. If clipping warnings appear, lower the input level at the source.

[![Audio settings. Set the input, playback output, export mix and Whisper options.](../images/audio.png)](../images/audio.png)

**Settings → Audio → ZIP mix format** sets the portable mix format for new sessions. The default is AIFF on macOS and MP3 elsewhere. Power Word Quill generates the mix during ZIP export, independently of playback volume. If encoding is unavailable, the ZIP includes a WAV mix. Export needs temporary disk space on the destination volume. macOS bundles FFmpeg. Linux and Windows use the FFmpeg installation described below.

## Language and accessibility

In **Settings → General → Localization**, choose English, Deutsch, Français, Español, 简体中文, 日本語 or 한국어 and save. The language changes interface labels, tooltips and common messages locally. Campaign content, imported reference excerpts and recordings keep their original language. Speech recognition still expects English. The bundled model is `small.en` and the decoder requests English even with a custom model.

Under **Accessibility → Colour vision**, try **Deuteranopia**, **Tritanopia**, **Protanopia** or **Monochrome**. Choose whichever makes the symbols and colours easiest to distinguish. These presets adapt [classification tabs](editing.md#classify-dialogue) and highlights. Your overall theme stays in place. **Standard** keeps the original palette and compact layout.

[![Comparison of Standard and the four adapted palettes. Each adapted palette uses six tag symbols and ten numbered highlight swatches.](../images/colour-vision.png)](../images/colour-vision.png)

The same symbol appears on the tag and beside its name. The numbered sticky notes match the picker, the transcript and the Highlights panel. Each line shows up to three markers in reading order and a count for any others. Hover over a marker to read its colour name and passage. A plain note icon means the highlight follows the theme. All modes underline highlighted passages.

The numbers identify the original colour choices even if the display colours differ. For example, number 5 always matches [`colour:purple`](search.md). Switching presets leaves stored colours and saved searches intact.

Use **Accessibility** in the same tab for high contrast in light or dark mode, reduced motion and persistent notices. Use **−** and **+** to preview transcript and Review Queue text at 75% to 200% in 5% steps. Save to keep the size or cancel to restore it. The system's reduced motion preference at launch also applies. Disabling high contrast restores your chosen theme.

The six translations are AI drafts. To improve one, edit its UTF-8 JSON file in [crates/quill/locales](https://github.com/vechs/power-word-quill/tree/main/crates/quill/locales). Change only the values. Preserve the English keys and all placeholders. Named placeholders such as `{speaker}` can move within the sentence. Keep anonymous `{}` placeholders in order. Missing strings fall back to English. Run `cargo test --locked -p power-word-quill i18n` and rebuild to see changes.

## Appearance and window controls

The toolbar places the campaign picker and its attached edit pencil between Settings and the light/dark switch, followed by Capture. The edit pencil is disabled until a campaign is selected. **Follow live** beside Review Queue starts on. A broadcast icon means the view follows new speech. Turn it off to read older entries without stopping capture. The switch shows a plain thumb while off.

Open **Settings → Theme**. The toolbar switch and appearance buttons put **Light** on the left and **Dark** (the default) on the right. Choose an appearance and a colour card to preview the whole window. **Save changes** remembers both choices on this device. **Cancel** restores the previous appearance. The sun or moon switch beside the campaign changes modes immediately within the same theme.

Choose **Custom** beside **Solarized** and **Everforest** to edit **Background**, **Text**, **D20** and **Quill**. Enter six HEX digits with or without a leading `#` (for example, `#91DFBA`). Each complete colour updates the preview. **Light** and **Dark** each have four independent values. **Reset** restores just the displayed mode. Saving checks both modes and takes you to any invalid field.

[![Themes. Preview a palette in light or dark mode, or define custom colours.](../images/themes.png)](../images/themes.png)

The app uses these colours to build a palette of 15 roles, including surfaces, borders, selection and highlights. The D20 and quill colours also supply the primary and secondary accents. The logo keeps the exact colours you choose for those two parts. The app adjusts surfaces and text for readability, so some displayed colours may differ from the values you enter.

The eleven original themes are **Original Gold** (the default), **Moonmint**, **Gilded Grove**, **Frost Rune**, **Starweaver**, **Phoenix Down**, **Verdant Seal**, **Royal Script**, **Dragonblood**, **Deepwater** and **Iron Gall**. There are also light and dark variations inspired by [Catppuccin](https://catppuccin.com/palette/), [Dracula](https://draculatheme.com/spec), [Gruvbox](https://github.com/morhetz/gruvbox), [Tokyo Night](https://github.com/folke/tokyonight.nvim), [Solarized](https://ethanschoonover.com/solarized/) and [Everforest](https://github.com/sainnhe/everforest). Small text and controls use contrast-adjusted colours. The launcher keeps the gold icon. The 48 px Raven appears inside the Assistant panel.

Drag the top strip beside the window controls to move the window. Double-clicking that strip uses your desktop’s window behaviour. The toolbar beneath it stays interactive. macOS keeps its native traffic lights. Windows has minimize, maximize or restore, and close controls on the right. On Wayland, the app requests client-side decorations, follows the desktop's button layout when available and leaves tiled edges to the compositor. Right-click the top strip on Windows or Wayland for the system menu where supported.
