# Shared by macOS and Linux builds. Never use a cached archive without
# checking it against the same digest as a fresh download.
if command -v sha256sum >/dev/null; then
    sha256=(sha256sum)
else
    sha256=(shasum -a 256)
fi

fetch() {
    local name=$1 url=$2 sha=$3 mirror=${4:-} file="$DOWNLOADS/$1" part
    mkdir -p "$DOWNLOADS"
    if [[ ! -f "$file" ]]; then
        part=$(mktemp "$file.partial.XXXXXX")
        echo "Fetching $name" >&2
        if ! curl -fsSL --retry 4 -o "$part" "$url"; then
            if [[ -z "$mirror" ]] || ! curl -fsSL --retry 4 -o "$part" "$mirror"; then
                rm -f "$part"
                echo "Download failed for $name" >&2
                return 1
            fi
        fi
        if ! printf '%s  %s\n' "$sha" "$part" | "${sha256[@]}" -c -; then
            rm -f "$part"
            echo "SHA-256 verification failed for $name" >&2
            return 1
        fi
        mv "$part" "$file"
    else
        printf '%s  %s\n' "$sha" "$file" | "${sha256[@]}" -c - || {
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
        if [[ "$BUILD_HOST" == linux-* ]]; then
            ar p "$archive" data.tar.xz | tar -xJf - -C "$temp"
        else
            /usr/bin/tar -xOf "$archive" data.tar.xz | /usr/bin/tar -xf - -C "$temp"
        fi
        mv "$temp" "$dest"
    fi
}
