Power Word Quill for Linux Wayland

Keep the archive together and run ./power-word-quill in a Wayland session.
The archive includes the Whisper adapter, model and PipeWire frame reader.
Install the dynamic libraries and command-line tools listed under Linux
Wayland desktop in README.md. The host provides the GPU driver, Vulkan
loader, Wayland, XKB, fonts, PipeWire and desktop portal. FFmpeg, Tesseract
with English data and Poppler utilities are also required for full operation.

On NixOS use nix run . from the source checkout. The flake supplies the
application dependencies. Enable your compositor's portal and PipeWire on
the host.
