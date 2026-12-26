"""Generate a synthetic corpus once, then score one or more whisper-accuracy builds."""
import array
import hashlib
import json
import math
from pathlib import Path
import random
import re
import subprocess
import sys
import tempfile
import time

RATE = 16_000
CASES = {
    "clean": [
        "The gate is locked from the other side.",
        "Captain Lark left the silver key at the harbour.",
        "I want to search the room before we leave.",
        "Do you remember where we left the horses?",
    ],
    "short": ["Yes.", "Right.", "Wait!", "No."],
    "quiet": [
        "The river is rising.",
        "Take the second door on the left.",
        "We should wait here.",
        "Look behind the statue.",
    ],
    "noise": [
        "Do you hear footsteps on the stairs?",
        "My shield is still in the boat.",
        "We need to cross the bridge before sunrise.",
        "There are three torches on the wall.",
    ],
    "pause": [
        "We should return the letters to the captain before the end of the day.|Then we can go back to the harbour.",
        "I would like to check the tracks on the ground outside the stable.|Do they lead to the forest?",
        "When we get to the other side of the river we will set up camp.|We can rest there until morning.",
        "The guard at the entrance told us to follow the path to the tower.|I think we should listen to him.",
    ],
    "continuous": [
        "If the tunnel leads back to the village we can get inside without being seen by the guards on the eastern wall.",
        "I am going to run across the courtyard and try to open the wooden door before the dragon comes around the corner.",
    ],
    "boundary": [
        "While the rest of you are talking to the guard I will go and check the far side of the building.|Meet me by the old oak tree after sunset.",
        "I think we should leave the horses at the inn and continue on foot until we reach the first waterfall.|The rocks are too slippery up there.",
        "The last time we came through this part of the forest there were wolves near the stream to the north.|They followed us all the way back to town.",
        "If you are going to open the chest please make sure that everyone else is standing on the other side of the room.|I can see a wire under the lid.",
    ],
    "long": [
        "Before we go back into the tunnel I want to make sure that we still have enough food and water to last until we can get back to the ship tomorrow morning.",
        "There is a small village on the other side of the mountain where we might be able to find a guide who knows how to get into the castle through the old kitchens.",
    ],
    "negative": ["", "", ""],
}


def speak(text, voice, path):
    subprocess.run(["say", "-v", voice, "-r", "170", "-o", path, text], check=True)
    data = subprocess.check_output(["ffmpeg", "-v", "error", "-i", path, "-ac", "1",
                                    "-ar", str(RATE), "-f", "f32le", "-"])
    samples = array.array("f", data)
    active = [i for i, value in enumerate(samples) if abs(value) > 0.002]
    if not active:
        raise ValueError(f"No synthetic audio from {voice}. Check voice availability and speech synthesis access.")
    return samples[active[0]:active[-1] + 1]


def generate(folder):
    folder.mkdir()
    rng = random.Random(42)
    manifest = []
    with tempfile.TemporaryDirectory() as tmp:
        for group, texts in CASES.items():
            for i, text in enumerate(texts):
                samples = [0.] * (RATE // 4)
                if text:
                    for j, sentence in enumerate(text.split("|")):
                        if j:
                            samples.extend([0.] * 4000)
                        voice = ["Samantha", "Daniel"][i % 2]
                        pcm = speak(sentence, voice, Path(tmp) / "clip.aiff")
                        gain = (0.0014 if group == "quiet" else 0.04) / math.sqrt(
                            sum(x*x for x in pcm) / len(pcm))
                        samples.extend(x * gain for x in pcm)
                else:
                    samples.extend([0.] * RATE * 3)
                samples.extend([0.] * RATE)
                noise = [0., 0.002, 0.009][i] if not text else (0.008 if group == "noise" else 0.)
                if noise:
                    samples = [x + rng.gauss(0, noise) for x in samples]
                name = f"{group}-{i}.f32le"
                data = array.array("f", samples).tobytes()
                (folder / name).write_bytes(data)
                manifest.append([name, text.replace("|", " "), hashlib.sha256(data).hexdigest()])
    (folder / "manifest.json").write_text(json.dumps(manifest, indent=2))


def alignment(reference, hypothesis):
    """Minimum edits for short clips. Prefer a substitution when costs tie."""
    costs = [list(range(len(hypothesis) + 1))]
    for i, word in enumerate(reference, 1):
        row = [i]
        for j, token in enumerate(hypothesis, 1):
            row.append(min(costs[-1][j] + 1, row[-1] + 1,
                           costs[-1][j-1] + (word != token)))
        costs.append(row)
    i, j = len(reference), len(hypothesis)
    while i or j:
        if i and j and costs[i][j] == costs[i-1][j-1] + (reference[i-1] != hypothesis[j-1]):
            yield reference[i-1], j-1
            i -= 1
            j -= 1
        elif j and costs[i][j] == costs[i][j-1] + 1:
            yield None, j-1
            j -= 1
        else:
            yield reference[i-1], None
            i -= 1


def tokens(text):
    return re.findall(r"\w+", text.lower())


def evaluate(text, segments, evidence):
    hypothesis, details = [], []
    for segment in segments:
        if segment["text"] in {"[BLANK_AUDIO]", "(silence)"}:
            continue
        spoken = tokens(segment["text"])
        aligned = [(token, word) for word in segment.get("words", [])
                   for token in tokens(word["text"])]
        hypothesis.extend(spoken)
        # Older binaries may have no timing metadata. Never guess a score.
        if [token for token, _ in aligned] == spoken:
            details.extend(word for _, word in aligned)
        else:
            details.extend([None] * len(spoken))
    errors = 0
    for expected, index in alignment(tokens(text), hypothesis):
        if index is None:
            evidence["deletions"] += 1
            errors += 1
            continue
        wrong = expected != hypothesis[index]
        errors += wrong
        word = details[index]
        if word is None:
            bucket = "unscored"
        elif word["confidence"] < 0.65:
            bucket = "underlined"
        else:
            bucket = "higher"
        evidence[bucket][0] += wrong
        evidence[bucket][1] += 1
        if wrong and expected and word and any(tokens(choice) == [expected]
                                               for choice in word.get("alternatives", [])):
            evidence["offered_correct_spelling"] += 1
    return errors


def counters():
    return {"underlined": [0, 0], "higher": [0, 0], "unscored": [0, 0],
            "deletions": 0, "offered_correct_spelling": 0}


def file_digest(path):
    digest = hashlib.sha256()
    with open(path, "rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def score(folder, binary, model):
    manifest = json.loads((folder / "manifest.json").read_text())
    paths = []
    for name, _, digest in manifest:
        paths.append(folder / name)
        if hashlib.sha256(paths[-1].read_bytes()).hexdigest() != digest:
            raise ValueError(name)
    started = time.perf_counter()
    result = subprocess.check_output([binary, model, *paths], text=True)
    elapsed = time.perf_counter() - started
    evidence = counters()
    controls = 0
    totals = {}
    if len(result.splitlines()) != len(manifest):
        raise ValueError("Missing decoder output")
    for (name, text, _), output in zip(manifest, result.splitlines()):
        segments = json.loads(output)
        # Match the live worker's exclusion of non-dialogue decoder markers.
        reference = tokens(text)
        errors = evaluate(text, segments, evidence if reference else counters())
        controls += int(not reference and errors > 0)
        group = name.split("-")[0]
        counts = totals.setdefault(group, [0, 0, 0, 0])
        counts[0] += errors
        counts[1] += len(reference)
        counts[2] += int(errors == 0)
        counts[3] += len(segments)
        print(name, errors, [s["text"] for s in segments])
    print("Scored speech [word errors, decoded words] and counts", json.dumps(evidence))
    print("Controls with false speech", controls)
    print("Seconds including decoder startup", round(elapsed, 3))
    print("Corpus SHA-256", hashlib.sha256((folder / "manifest.json").read_bytes()).hexdigest())
    print("Model SHA-256", file_digest(model))
    print("group: [word errors, reference words, exact clips, decoded segments]")
    print(json.dumps(totals, indent=1))
    print("Speech totals", [sum(v[i] for k, v in totals.items() if k != "negative")
                             for i in range(4)])


if __name__ == "__main__":
    if len(sys.argv) == 3 and sys.argv[1] == "generate":
        generate(Path(sys.argv[2]))
    elif len(sys.argv) == 5 and sys.argv[1] == "score":
        score(Path(sys.argv[2]), *sys.argv[3:])
    else:
        sys.exit("Use generate NEW_DIRECTORY or score DIRECTORY BINARY MODEL")
