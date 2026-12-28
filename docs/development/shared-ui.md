# Shared UI experiment

The experiment lives on the `prototype/ui-prototype` branch. The shipping desktop is the visual reference. The existing browser editor and the server's web client remain independent launch paths. The experiment must run with synthetic content and no account.

## 1. Audit the existing surfaces

| Surface | Current renderer and responsibility | Candidate for sharing |
| --- | --- | --- |
| Desktop | GPUI, Kit Base root and text fields, window-level picker, virtual transcript | Palette, icons, controls and Knowledge presentation |
| Browser editor | GPUI WebAssembly transcript with DOM file, search, audio and editing controls | GPUI views where text input and focus work, browser file and media integration in the host |
| Server | HTML, JavaScript and CSS with a separate demo renderer | Design variables first, a measured Knowledge experiment before replacing any route |
| Android | GPUI Mobile, separate Cargo workspace and Android platform services | Portable tokens and controls, adapted touch targets and navigation |

The desktop Original Gold dark surface uses paper `#281925`, D20 `#ffd66b` and text `#fff4dc`. The server originally used `#231721`, `#ffda76` and `#fff5df` for similar roles. Set colours through semantic roles. Keep headings distinct from compact action labels, reserve filled accent buttons for primary actions and show selection with shape or weight as well as colour. Keep icon slots replaceable, with a stable accessible action name regardless of the chosen artwork. Avoid replacing infrequent or ambiguous actions with unlabelled icons.

### Choose the smallest suitable control

[DropdownButton](https://gpui-kit.com/component/dropdown_button/) combines an action and a menu. [Combobox](https://gpui-kit.com/component/combobox/) supports searching choices. These styled components are distinct from PWQ's pinned `gpui-base` dependency. Base exposes controlled primitives such as `Select` and `Combobox` and leaves the visual elements to us.

Use a single select for a small list of values, a searchable combobox for a roster and a split button for Capture. The transcript picker in `crates/quill/src/ui/pickers.rs` constructs choices only on open and anchors a virtual list above the surrounding UI. Before migrating it, check edge placement inside sheets, long lists, rapid prefix typing, nested back navigation, focus return, Tab, Shift+Tab, Escape and the two-dimensional swatch grid. A two-choice picker needs the same keyboard checks as a large one.

### Data boundaries

The host owns credentials, access checks, transport, files, storage and effects. Pass only permitted entries to a view. Rebuild the view when identity or campaign changes. Never send hidden data and rely on a rendering filter. A view owns selection and transient drafts. A reusable component receives its label, glyph, state and action. Keep application-specific styling and graph rendering in local crates so they can be iterated on without a GPUI fork.

The [GPUI Kit mobile guide](https://gpui-kit.com/docs/mobile/) covers mobile integration. PWQ's Android build pins the published GPUI runtime and the desktop patches GPUI to a vendored revision. Check that each binary resolves one runtime. Matching version numbers alone do not guarantee compatible Rust types across package sources.
