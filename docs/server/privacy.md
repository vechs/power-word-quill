# Who can read a backup?

**PWQ Server can read published content.** Use a host you trust. The same rule applies to self-hosting and managed hosting. HTTPS protects traffic in transit. Campaign permissions limit what members can retrieve through PWQ. Neither prevents an administrator with sufficient database and storage access from reading published content.

If a campaign must stay private from the operator, keep it on your devices. You can keep an encrypted copy of a local export in separate storage while continuing to use PWQ locally.

| What you need | What to keep | What it restores |
| --- | --- | --- |
| Move a session | A [verified transfer ZIP](../guide/library.md#transfer-sessions-between-computers) | Session history and available audio, including private material |
| Recover the original workstation | A separate protected backup of your transcript root, linked vaults and settings | Local archives, private state and external documents |
| Restore a deployment | Coordinated [database and media backups](deploy.md) | The shared service, including account and membership state |
| Keep a private copy on untrusted storage | An encrypted file and separately held recovery key | Only what you encrypted |

## Encrypt a session copy offline

This optional procedure uses the independent [age command-line tool](https://github.com/FiloSottile/age). PWQ neither runs it nor stores its keys. First practise with synthetic material. Use a private, encrypted local disk outside cloud-synced folders, a new directory, and a shell that stops on errors. Do not use existing output names.

1. In **Storage Manager → Back up ZIP**, create `session.zip`. Wait for **Backup verified**. Keep the original library.
2. Generate the recovery identity **once**. Keep the secret `recovery.key` offline, separately from the backups. Save a second protected copy where you can recover it after losing the computer. The public recipient file can stay on the backup computer. Verify its contents against your own trusted copy before each backup.

```sh
set -eu
umask 077
age-keygen -o recovery.key
age-keygen -y recovery.key > recipient.txt
```

3. For each backup use a new output file. Only the public recipient is needed here.

```sh
set -eu
umask 077
age -R recipient.txt -o archive.zip.age session.zip
```

4. Practise recovery on a trusted device. Supply the offline identity. Compare with the original while you still have it. Use **Import from ZIP** in an isolated test library after successful decryption.

```sh
set -eu
umask 077
age --decrypt -i recovery.key -o verified.zip archive.zip.age
cmp session.zip verified.zip
```

Only copy `archive.zip.age` to the storage provider. Protect the original ZIP, decrypted test output and key independently. File names, sizes, upload times and account information may still be visible. Use versioned storage and keep a separate trusted record of which backup is current. Encryption alone cannot prevent deletion, replacement or rollback. A PWQ password reset cannot recover a lost key. If a key is disclosed, generate a new identity for future copies and review who might hold the earlier files.

## What encrypted collaboration would change

An encrypted backup can be stored as opaque bytes. Sharing a working campaign with a changing group requires a different design. PWQ does **not** currently implement the following design.

| Area | Requirement for a future private workspace |
| --- | --- |
| Joining and recovery | Verify each device through an already trusted device or an independent recovery key. Store device secrets in OS-protected storage. A server login or a QR sign-in alone must never grant decryption rights. |
| Membership | Limit decryption to the intended readers of each document, track and GM block. Rotate access for future revisions after removal. Decide explicitly whether new members can read earlier history. Offline copies cannot be recalled. |
| Search, links and alerts | Build the index on each trusted client. Keep titles, snippets, mentions and notification text off the host. Define what routing metadata the host still needs. |
| Processing | Run transcription and Assistant jobs on trusted endpoints. Sending readable data to a remote worker or model would require a separate decision for that content. |
| Browser | A client freshly downloaded from an untrusted operator could disclose keys. Require independently trusted client delivery before giving a web client access. |
| Backups and conflicts | Preserve encrypted versions with ownership and revision checks. Test lost devices, reinstall, offline edits, rollback, removal, and recovery before offering migration. |

Use established, reviewed protocols for group membership and key updates. [Messaging Layer Security](https://www.rfc-editor.org/rfc/rfc9420.html) addresses asynchronous group key management. File formats, historical access, trusted client distribution and account recovery would still need explicit designs. Keep the current publication boundary visible and retain private local originals until any future migration can be verified independently.
