# Read transcripts on Android

[Power Word Quill for Android](../development/android.md) is an experimental ARM64 reader. Pair once to browse **all current and future campaigns and sessions** on a computer, including live transcripts. Only authorise a phone you trust with that entire library. To share just one session, use [Open in Browser](library.md#share-one-session-in-a-browser).

For a shared campaign that stays online when the desktop closes, [connect to PWQ Server](../server/readers.md). The two connections have independent access controls and offline copies.

## Pair your phone

1. Put both devices on the same trusted local network. On the computer open **Settings → Connected Devices**, enable **Share on local network** and select **Pair Device**. Keep the tab open.
2. On the phone open **Local Sync → Scan QR code**. Allow camera access and point the phone at the computer’s code. If you cannot use the camera, choose **Copy pairing code** on the computer and **Enter pairing code** on the phone. Keep that code private. It works once and expires after three minutes.
3. Compare the device ID on the phone with the pending request on the computer. If they match, click **Authorise** on the computer. Reject any unexpected request. Scanning alone gives no access to the library.
4. Tap **View campaigns**, choose a campaign and open a session. The computer can stay on a different campaign. No further approvals are needed for new sessions.

## Read and revisit a session

Swipe right from the left edge or tap the menu icon. **Actors** and **Highlights** jump to the relevant dialogue. **References** lists reference and article titles. The cog opens **Settings** for text size, live following and colour vision options.

Long-press a highlight to pick one of ten sticky note colours from the two-row grid. Your choice stays on this phone. **Use desktop colour** restores the shared appearance. Transcript edits and recording remain on the computer.

The phone saves sessions as you open them. Look for **Saved offline** before disconnecting. The reader keeps an encrypted copy on the device and refreshes when the desktop is available again. It receives text, speaker and actor labels, timestamps, classifications and highlights with their explicitly shared notes. Audio, previous revisions, binned entries, full reference documents and credentials stay off this connection.

Open [Knowledge](knowledge.md#knowledge-on-android) to write in the selected campaign’s private phone journal. It stays separate from desktop files and server publications.

### Review session on Android

With a session open, choose **Review session → Filters** from the drawer. For example, combine **In Character** and **No actor** to find passages that might need a character. Choose a specific actor or limit results to entries with or without highlights. **Show results** returns to the matching entries. Tap the dialogue to see it in context. Android Back returns to the filtered list.

These filters work offline on the loaded transcript. They do not use confidence scores or modify the desktop Review Queue. They reset when you switch sessions or libraries. Local Sync stays read-only. With a [server session](../server/readers.md#correct-a-server-transcript), authorised editors can also use the pencil beside a result.

In this synthetic 600-entry session the filters find 50 highlighted lines spoken as Captain Lark. Selecting the third match opens the transcript at 18:00:33.

| Combine filters | Read the source |
| --- | --- |
| [![Review filters for In Character, With highlights and Captain Lark](../images/android-review.png)](../images/android-review.png) | [![The selected passage at 18:00:33 with nearby lines in the transcript](../images/android-review-jump.png)](../images/android-review-jump.png) |

## Stop sharing or change computers

- **Share on local network** takes effect immediately, starts off and remembers your choice across desktop launches. Turning it off disconnects everyone while keeping pairings.
- **Revoke** in **Connected Devices** disconnects one phone and blocks future access. It cannot remotely erase downloaded sessions.
- **Forget desktop** under **Local Sync** clears the phone’s pairing and downloaded sessions. Private phone journals are stored separately. Export entries you want to keep before changing computers. The phone pairs with one computer at a time. To remove both ends, also revoke the phone on the computer.

## If the computer is missing

Keep the desktop app open and check that sharing is enabled. Allow local network access if prompted. Guest Wi-Fi can block connections between devices. Discovery uses Bonjour or mDNS and the connection uses a private IPv4 address with a TCP port in the range 49152–65535. A QR code includes the current address, so you can pair even if discovery is unavailable. After a network change, restart sharing and retry on the same network. Avoid public port forwarding.
