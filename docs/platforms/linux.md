# Linux Wayland dependencies

Use an amd64 or arm64 glibc desktop with a Wayland session. Discord itself can use XWayland. The app uses shared system libraries and tools. The archive contains the application, `libCallWhisper.so`, the English model, the PipeWire frame reader and notices. Keep the extracted directory together. No private system loader or launcher is needed.

| Function | Host runtime dependencies |
| --- | --- |
| Startup and keyboard | glibc 2.28 or newer, Wayland client and cursor, libxkbcommon, XKB data, compose locale data, Fontconfig, FreeType and installed fonts |
| GPU | Vulkan loader (`libvulkan.so.1`) and a working vendor driver/ICD, plus Wayland EGL and libEGL for the GL fallback. The packaged Whisper adapter loads Vulkan even with CPU inference selected. |
| Screen and audio | User D-Bus session, xdg-desktop-portal with the compositor's ScreenCast backend, PipeWire library and services, a session manager such as WirePlumber, `pw-dump`, `pw-record` and `pw-play` |
| Media and references | FFmpeg with MP3 and Vorbis encoders, FFprobe for recording imports, Tesseract with English language data, Poppler utilities (`pdftotext`) |
| Optional cloud assistant | A desktop Secret Service, such as an unlocked GNOME Keyring |

For example, on Debian 13 with GNOME, install these packages alongside the appropriate GPU driver. On arm64, replace `amd64` with `arm64` in the archive and directory names below. Substitute your compositor's portal backend on other desktops. A tiling compositor may also require a separate file chooser portal.

```sh
sudo apt install libwayland-client0 libwayland-cursor0 libwayland-egl1 libegl1 libvulkan1 \
  libxkbcommon0 xkb-data libx11-data libfontconfig1 libfreetype6 fonts-dejavu-core \
  dbus-user-session xdg-desktop-portal xdg-desktop-portal-gnome \
  libpipewire-0.3-0t64 pipewire pipewire-bin wireplumber \
  ffmpeg tesseract-ocr tesseract-ocr-eng poppler-utils
sha256sum -c power-word-quill-linux-amd64.tar.gz.sha256
tar -xzf power-word-quill-linux-amd64.tar.gz
cd power-word-quill-linux-amd64
./power-word-quill
```

If a library cannot load, check `ldd ./power-word-quill` and `ldd ./tools/quill-pipewire-frames`. Some libraries, including Wayland, load on demand. Confirm that `WAYLAND_DISPLAY` is set, `pw-dump` works and your desktop's portal offers screen sharing. Development builds without the native frame reader can use GStreamer's `gst-launch-1.0`, PipeWire plugin and base video plugins.

[NixOS](nixos.md) · [Test portal capture and acceleration](probes.md)
