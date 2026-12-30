# Ask about your campaign

[![Assistant. A fictional example answer about the tide key draws on the transcript and a reference.](../images/assistant.png)](../images/assistant.png)

Local transcription, search and **Review Queue** work without an API key. Use the gear in the left **Assistant** panel or open **Settings → Assistant** to choose a provider and model or type a model ID. The panel shows the current sharing scope. In a question, **Enter** starts a new line. Click **Ask**, press **Command+Enter** on macOS or **Ctrl+Enter** on Linux and Windows to send. You can select answer text and expand the list of tools used. The cloud provider adapters use [OpenAI Responses](https://developers.openai.com/api/docs/guides/text), [Gemini’s OpenAI-compatible endpoint](https://ai.google.dev/gemini-api/docs/openai), [Claude Messages](https://platform.claude.com/docs/en/api/messages/create) or [Grok Chat Completions](https://docs.grok.com/developers/rest-api-reference/inference/chat-completions).

## Provider and sharing scope

[![Assistant settings. Choose a model and limit the context shared with it.](../images/assistant-settings.png)](../images/assistant-settings.png)

- GPUI uses macOS Keychain, the Linux desktop keyring or Windows Credential Manager. For a cloud provider, unlock the credential store, copy the API key, choose **Store key from clipboard** and clear the clipboard and any clipboard history. Use **Forget key** to remove the saved credential. Key changes take effect immediately, even if you cancel Settings. Keys are separate per provider.
- **Ask** sends your question, campaign and cast information, and relevant text from the selected session or All Sessions to the chosen provider. The initial request includes up to 350 selected entries with nearby dialogue. Settings can add up to 45 entries from other sessions and 10 active reference excerpts. Each question stands alone unless you choose **Follow up**. Audio and captured frames stay local. The OpenAI adapter sets `store` to false. Check the provider’s [data controls](https://developers.openai.com/api/docs/guides/your-data) before sharing sensitive material.
- **Ask can use local tools automatically.** Cloud providers use your saved key. Local servers work without one. You can leave the Local MCP server off. A tool-capable model can list sessions, request further pages of dialogue, check the roster and cast, search transcripts and active references, propose corrections and suggest highlights. Power Word Quill runs the tools locally and sends results back to the model. The panel shows tool activity during the question and lists calls with the answer.
- **Sharing scope** applies to every lookup. With a session selected, enable **Include other sessions** to allow more of the same campaign. **All Sessions** already includes the full campaign. Only **Include active references** enables reference search. Binned entries and inactive references are excluded. For example, select All Sessions and ask “When did the party first hear about the treaty? Cite the session and speaker.”
- **Tool calls per question** defaults to 8 and accepts 0–32. Each follow-up can incur additional API charges. Calls in parallel count separately. The Assistant can send up to 512 KiB of additional tool results in one question. At the limit the model gets a final chance to answer without more calls. Choose **Stop after this request** to prevent further calls. Set the limit to **0** for a single request, including when using a model without tool support.

The Assistant sends dialogue in chronological order within each excerpt list. Each row contains a line number, UTC Unix milliseconds (or null), speaker, actor, classification and corrected text. A line number applies only to this question. PWQ maps it back to the source session and entry on your device. It can include session IDs for tool navigation, reference keys, approved material IDs and relevant public Foundry event details. The content itself can still contain personal information.

## Save and continue an answer

Choose **Save answer** to keep a question and answer on this device. The button next to it switches between **7 days** and **30 days**. Open **Saved answers** from the history icon to search, check the expiry date, reopen or remove an exchange. The private history holds the latest 20 saved answers per campaign. PWQ removes expired entries the next time you open or update that history. It stores questions, answers, source checks and read-only lookup arguments in the local campaign folder. Treat backups of this folder as private.

**Follow up** includes the last question and answer when you next choose **Ask**. You can continue for up to five turns. Choose **New question** to start fresh. Opening a bookmark makes no provider request. PWQ checks the original model, sharing scope, excerpts and read-only tool results before opening or reusing it. Changing a reference, editing a transcript, adding new evidence or withdrawing access can make an old answer unavailable. You can still delete it.

Expand **Sources** to see the session and time for each numbered citation. Select a citation to jump to the transcript or use the link icon to copy a private entry link. Opening a link still requires the local campaign.

When **Include active references** is enabled, ask the Assistant to cite the relevant sections. A label like **[R1]** points to a section supplied in that answer’s context or reference search. Expand **Sources** and select its title to open the document. Imported editions with stable section numbers have a copy-link button. PWQ checks the section and its active status before opening or reusing the answer. A changed section or retired edition can make an earlier answer unavailable.

Use the note icon to create a private Notebook draft or the Knowledge icon to start an unverified Knowledge draft. PWQ keeps cited reference sections and links numbered transcript citations to entries supplied with the question or returned by transcript, marker or Foundry event tools. An unknown or ambiguous line ID cannot create a link. Check that the quoted lines support the answer before sharing it. Deleting a saved answer leaves separately created drafts intact.

## Explore participation and events

Try “How many lines were attributed to each actor?” or “Find the scene where the first public check occurred and quote the following dialogue.” The Assistant can count speech, find chapter and scene boundaries, and look up recorded Foundry events within its permitted sessions. Word counts use whitespace and speaking times are estimates from timed transcript entries.

## Include individual notes

Open **Review access** under Ask or **Knowledge → Journal → Tool access** to see which private entries Assistant and MCP can read. This collection lists entries with pending proposals first. Check the quoted evidence and choose **Reject** or **Open as draft**. You can revoke each permission separately here. To grant new access, open the original entry in its collection.

Open a saved local Notebook or Knowledge entry. Choose the sparkle icon **Tool access → Allow Assistant** to let the Assistant search its title and text, including any excerpts you pasted. For Knowledge, the category and claim status are included. This applies to the Assistant provider selected when you ask a question, even if you switch providers later. Leave it off for private information.

Select **All Sessions** or enable **Include other sessions**. Ask “Compare the accounts of the lighthouse in approved notes and the transcript. Which are theories?” The Assistant can request excerpts or read the approved body in pages. To ask about a Foundry journal, first import the permitted content to a private entry and approve it for Assistant. There is no live library access. Separate secret blocks, images, discussions and drafts stay private. Saving an edit clears permission. Use **Revoke Assistant** to stop future access without editing. External MCP clients have a [separate permission](mcp.md#search-approved-notes).

An answer can cite the version it read with a label such as **[M1]**. Expand **Sources** to see its collection and title. Select the title to open the entry in Journal or click the link icon to copy a private PWQ link. This link grants no access to another player. PWQ verifies the exact saved version and the Assistant grant before listing sources, opening an entry, copying a link or creating a draft. A new private draft links these entries in citation order. As with any other saved link, later edits to the original entry can change what you see when following it.

Try “Find confirmed events about travel that mention the beacon. List player theories separately.” The Assistant can [filter approved material](mcp.md#search-approved-notes) by kind, category, claim status and English concept. A word such as “ferry” is a clue to a topic. Check the cited passage and its status before relying on the answer.

For a campaign recap, try “Use approved Knowledge entries to recap our last few sessions. Cite each entry, keep disputed accounts separate and list three leads to check.” The Assistant can [review excerpts and compare approved accounts](mcp.md#review-campaign-evidence) or [search across sources](mcp.md#search-across-sources) using literal phrases and related English cues. Check the sources before sharing. These tools cannot read private aliases, separate details or unpublished drafts.

Try “Suggest a link between the lighthouse entry and the ferry log. If their accounts disagree, propose a contradiction.” Approve both notes for the same tool first. Open **Tool access** on the target note to compare the two quotations. **Reject** discards the proposal. **Open as draft** lets you edit it before saving. A link keeps the existing claim status. Adding a paragraph to a Knowledge entry resets its draft to unverified. A contradiction makes a separate disputed claim with links to both accounts. Nothing is shared automatically.

Proposals wait in memory until you handle them or quit PWQ. If either source changes or you revoke its permission, discard the stale proposal. An existing draft must be finished first.

## Ask for changes

Try “Identify in-character lines where the actor is missing. Suggest the tag and the character together only when you have evidence.” The Assistant can propose a classification and fill a missing in-character role from Current Actors or campaign defaults. It can include a text correction in the same proposal. It cannot replace an existing actor or change the speaker.

For highlights, try “Mark descriptions of the town in blue, investigation clues in yellow and outstanding tasks in red. Give each task a short sticky note.” The model must identify an exact passage. Review the quoted text, colour and optional note before accepting. Accepted passages appear in **Highlights**. The model can search existing highlights by colour and see marked text. Private sticky-note bodies stay out of these read tools.

The model needs tool support and enough calls to examine the relevant lines. For a long transcript, narrow the request by session or [search expression](../guide/search.md). The separate [Curate review for Knowledge or Obsidian](../guide/knowledge.md#prepare-a-review) uses the same configured provider and model and has its own approval flow.

## Review queued entries with a model

- For an optional model review, open **Review Queue** and choose **Review session** between Refresh and Close. With All Sessions selected, choose **Review all sessions**. Check the flagged entry count, add optional instructions and confirm. Only entries still flagged in that queue are review targets. Saving a manual review before a later batch starts skips that entry. An empty queue makes no requests.
- Review sends current dialogue as `[number, UTC Unix milliseconds, speaker, actor, classification, text]`. Context rows use a null number. PWQ keeps line and session IDs locally, using temporary session indices for multiple casts. Speaker names, the GM, actor defaults and the active cast help check attribution. Public game events near a target can help check names. This compact format is specific to review. Ask and navigation tools can use identifiers for citations.
- Each cloud review request covers up to 80 queued entries plus up to four neighbouring queue entries on each side for context. If enabled, a batch can include up to 45 matching excerpts from other sessions and 10 active reference excerpts. Only share content you have permission to send. **Stop after this batch** keeps suggestions already received. Choose **View in Assistant** to review the proposed edits. Running the AI alone leaves the queue intact.
- Completed batches are remembered across restarts. A repeat review skips unchanged entries unless you enable the rerun option. Changes to nearby context, instructions, sharing settings, provider or model can make an entry eligible again. Pending suggestions only last while the app is open. Rerun unchanged entries if you need fresh proposals.
- Choose **Estimate** to preview the review workload locally. Manage spending limits with the provider that issued your API key. After an OpenAI review the Assistant shows reported token totals, including cache and reasoning details when available.
- Compare each proposal with its source and reason. Accept the changes shown together or reject to leave the entry alone. An edit made since the suggestion arrived prevents stale approval. Unresolved suggestions are held in memory until you quit.

[Run a local model](local.md) · [Configure an external MCP client](mcp.md) · [Review without a model](../guide/review.md)
