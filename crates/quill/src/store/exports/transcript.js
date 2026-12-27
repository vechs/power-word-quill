"use strict";
const query = document.querySelector("#query");
const entries = Array.from(document.querySelectorAll("article"), row => ({
    row, text: (row.parentElement.firstElementChild.textContent + " " + row.innerText).toLocaleLowerCase()
}));
function search() {
    const terms = query.value.trim().toLocaleLowerCase().split(/\s+/);
    let visible = 0;
    for (const entry of entries) {
        entry.row.hidden = !terms.every(term => entry.text.includes(term));
        if (!entry.row.hidden) visible++;
    }
    for (const section of document.querySelectorAll("section")) {
        section.hidden = !section.querySelector("article:not([hidden])");
    }
    document.querySelector("#count").value = visible + " / " + entries.length;
    document.querySelector("#empty").hidden = visible !== 0;
}
query.addEventListener("input", search);
search();

const player = document.querySelector("audio");
if (player) {
    const messages = new Map(JSON.parse(player.dataset.labels));
    const header = player.parentElement;
    const bar = playbackBar(player, key => messages.get(key) ?? key);
    header.append(bar);
    let current, cues, active, url;
    function load(track) {
        if (current === track) return;
        if (url) URL.revokeObjectURL(url);
        const parts = document.querySelectorAll('[data-part="' + track + '"]');
        const chunks = Array.from(parts, node => {
            const data = atob(node.textContent);
            const bytes = new Uint8Array(data.length);
            for (let i = 0; i < bytes.length; i++) bytes[i] = data.charCodeAt(i);
            return bytes;
        });
        url = URL.createObjectURL(new Blob(chunks, {type: "audio/mpeg"}));
        player.src = url;
        cues = Array.from(document.querySelectorAll('button[data-source="' + track + '"]'))
            .sort((a,b) => a.dataset.ms - b.dataset.ms);
        current = track;
    }
    document.querySelector("main").addEventListener("click", event => {
        const cue = event.target.closest("button[data-source]");
        if (!cue) return;
        load(cue.dataset.source);
        player.currentTime = Number(cue.dataset.ms) / 1000;
        player.play().catch(() => bar.querySelector(".pwq-play").focus());
    });
    player.addEventListener("timeupdate", () => {
        let lo = 0, hi = cues.length;
        while (lo < hi) {
            const middle = (lo + hi) >>> 1;
            if (Number(cues[middle].dataset.ms) <= player.currentTime * 1000) lo = middle + 1;
            else hi = middle;
        }
        const next = cues[lo-1];
        if (active !== next) {
            active?.removeAttribute("aria-current");
            next?.setAttribute("aria-current", "true");
            active = next;
        }
    });
    load("0");
}
