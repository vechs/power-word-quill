# Shared by the macOS-hosted build scripts. Never use a cached archive without
# checking it against the same digest as a fresh download.
fetch() {
    local name=$1 url=$2 sha=$3 file="$DOWNLOADS/$1" part
    mkdir -p "$DOWNLOADS"
    if [[ ! -f "$file" ]]; then
        part=$(mktemp "$file.partial.XXXXXX")
        echo "Fetching $name" >&2
        if ! curl -fsSL --retry 4 -o "$part" "$url" ||
           ! printf '%s  %s\n' "$sha" "$part" | shasum -a 256 -c -; then
            rm -f "$part"
            echo "Download or SHA-256 verification failed for $url" >&2
            return 1
        fi
        mv "$part" "$file"
    else
        printf '%s  %s\n' "$sha" "$file" | shasum -a 256 -c - || {
            echo "Remove the damaged cache file $file and retry." >&2
            return 1
        }
    fi
}

unpack() {
    local archive="$DOWNLOADS/$1" dest=$2 temp
    if [[ ! -d "$dest" ]]; then
        mkdir -p "$(dirname "$dest")"
        temp=$(mktemp -d "$dest.partial.XXXXXX")
        tar -xf "$archive" --strip-components=1 -C "$temp"
        mv "$temp" "$dest"
    fi
}

# macOS ships libarchive tar, which reads both the outer ar and its xz payload.
unpack_deb() {
    local archive="$DOWNLOADS/$1" dest=$2 temp
    if [[ ! -d "$dest" ]]; then
        mkdir -p "$(dirname "$dest")"
        temp=$(mktemp -d "$dest.partial.XXXXXX")
        /usr/bin/tar -xOf "$archive" data.tar.xz | /usr/bin/tar -xf - -C "$temp"
        mv "$temp" "$dest"
    fi
}
