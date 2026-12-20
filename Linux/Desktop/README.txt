Call Notes for amd64 Linux

Unpack the entire archive and keep its directory structure. Run
./call-notes-desktop in a Wayland session. On NixOS use ./run-nixos.sh
or bash ./run-nixos.sh if Bash is already installed.

The release bundles CPU and Vulkan Whisper, the English small model,
FFmpeg and local speaker-name OCR. It targets glibc 2.28. The desktop
supplies the GPU driver, screen-sharing portal, PipeWire, pw-record,
pw-dump and pw-play. PDF imports use pdftotext from Poppler.

See README.md for setup, microphone testing and the Linux Wayland guide.

This software is based in part on the work of the FreeType Team.
