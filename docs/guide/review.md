# Review Queue and Rewhisper

[![Review Queue. Listen to two flagged lines at their original positions.](../images/review.png)](../images/review.png)

**Review Queue.** Open the queue for the current session or All Sessions. Local language analysis flags likely transcription and attribution issues using the campaign roster, actor names, references and nearby dialogue. For a suggested campaign term, use **✓** to apply the displayed replacement or **×** to keep the original. Either choice marks the current version reviewed. Only accepting writes a text correction to JSONL. Other flags still need manual review. Double-click an entry to edit. Saved reviews leave the queue and advance playback when the top entry is resolved. Refresh to include new live entries. The queue and main player share the same recording and position. **Jump to** beside playback takes you to the corresponding entry.

## Review a batch

After recording, choose **Transcript actions (…) → Rewhisper session** for a specific session. For a smaller pass, use the ear in Multi-Select or beside a chapter or scene, or Shift-drag on the [waveform](playback.md#edit-on-the-waveform) and choose **Rewhisper range**. A range selects whole overlapping entries. Hybrid begins the session pass automatically.

The local pass skips manual inserts and edits, reviewed versions, merged groups, binned entries and Foundry events. It can also inspect up to eight seconds of a continuous gap before the next entry. **Cancel** stops the scan between clips. Listen to the original and accept or reject each proposal. Recovered dialogue opens separately so you can check the speaker before saving. Pending suggestions are temporary. Finish reviewing before leaving the campaign or quitting.

## Learn spellings for one campaign

Enable **Learn from corrections** in Campaign Settings. Correct the same short spelling in two different entries using the single-entry editor. The local Review Queue can then propose the change elsewhere. Dismissing a suggestion reduces its support. Conflicting spellings suspend that suggestion. Inspect **Learned spellings**, remove individual rules or forget them all, then save. Learning stays in the local campaign and does not train Whisper or send examples to a provider.

## Listen to one line again

Finish capture first. On a line with saved audio, choose the ear icon between Edit and Revision History. Rewhisper uses the mapped clip and up to one minute of unbinned dialogue on each side from the same session. One pass uses audio alone and two use context. It filters implausible outputs, prefers agreement and uses confidence to resolve disagreements.

A reliable replacement can update the entry. Use **Revision History** to check the change. If a following gap contains missed speech, review the separate draft and assign its speaker before inserting it. For supported [in-person recordings](table.md), directional processing can help isolate the selected seat during overlap. It leaves playback audio unchanged.

## Ask a model for a second opinion

Choose **Review session** in the queue. Check [provider scope, estimates and review batches](../assistant/overview.md) before sending anything. A suggested edit only changes the transcript when you accept it.
