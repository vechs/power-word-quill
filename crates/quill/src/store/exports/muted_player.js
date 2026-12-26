"use strict";
const player = document.querySelector("audio");
const statusLine = document.querySelector('[role="status"]');
statusLine.hidden = false;
function fail() {
    statusLine.hidden = true;
    document.getElementById("failure").hidden = false;
}
player.addEventListener("error", fail);
player.addEventListener("loadedmetadata", () => { statusLine.hidden = true; });
async function load() {
    // Keep decode work bounded per frame. Each part is independently encoded
    // so a large recording never needs a single data URL or JS string.
    const chunks = [];
    for (const part of document.querySelectorAll("script[data-part]")) {
        const data = atob(part.textContent);
        part.remove();
        const bytes = new Uint8Array(data.length);
        for (let i = 0; i < bytes.length; i++) bytes[i] = data.charCodeAt(i);
        chunks.push(new Blob([bytes]));
        if (chunks.length % 4 === 0) await new Promise(resolve => setTimeout(resolve, 0));
    }
    player.src = URL.createObjectURL(new Blob(chunks, {type: "audio/wav"}));
}
load().catch(fail);
