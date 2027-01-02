# Campaign intelligence

Review a completed server transcript or ask a question about it. You need permission to read, copy and edit the transcript. No recording upload is necessary. A workspace can use its own worker for all of these features.

## Start a review

Open **Transcript → Campaign intelligence** in the browser, [Curate on desktop](desktop.md#review-a-server-session) or [Review session on Android](readers.md#campaign-intelligence-on-android). Opening the history does not start inference.

1. Choose **Processing**. The default **Workspace worker** uses the model configured by your operator. **My allowance** and **Workspace allowance** send selected dialogue to a managed worker when available. Check with the operator about the model endpoint and its data retention before proceeding.
2. Open **Classification**. All six categories start enabled. For a narrative recap you might exclude Rules, Table Talk and Out of Character. In the browser, expand the selected line count for a local sample of the first three matches. The input size counts UTF-8 dialogue and the trimmed question once. It is a lower bound when searching other sessions. The server checks the final selection against the current allowance. The sample never runs a model. Filters apply to the server copy, so sync recent edits first.
3. Choose **Review session** for a recap and Knowledge proposals. For a specific answer, enter a question such as “What did we learn about the ferry?” and submit it.
4. The browser checks progress while the review panel is visible. You can close it and return to **Review history** in the same session on any signed-in device. Progress counts finished requests. History shows the reserved input size and any reported input and output tokens separately. The total can grow when the worker starts combining the findings.

Each review sends the worker and its configured model only the selected, current dialogue with its attribution. For example, `[1,1700000000123,"Robin","Finch","ic","The ferry arrived."]` includes a request-local number and UTC Unix milliseconds. A missing absolute timestamp is `null` on older or undated rows. PWQ never guesses it from a display clock or playback offset. The server keeps line identifiers for citations. Audio, Foundry events, private annotations and local files are excluded. Dialogue itself can contain private information. For an exact prompt preview and a smaller selection in the browser, use [Review a range](readers.md#draft-knowledge-from-selected-dialogue).

### Questions across sessions

**Include matching dialogue from other sessions** is optional. PWQ searches all eligible completed sessions in the campaign. It ranks matches on character names, speakers and dialogue using English word stems from up to 64 question terms. Mention earlier names in your question to find aliases. Classification and access filters apply before ranking. Passages matching all meaningful search terms rank ahead of partial matches. Merged lines already in this session do not reappear or incur a second charge. A current classification exclusion also excludes older copies of the same line. The worker receives at most 96 additional lines across 24 sessions, with at most 24 lines per session. The current session still contributes all selected dialogue. The search can miss synonyms, unrecorded aliases and low-ranked matches. In the browser use **Open source** on a citation to check the original line when you still have access.

Check the excerpts from other sessions before approving. PWQ checks access and versions again when you save. Changes to any included session invalidate the review. Approval saves a private answer linked to the first cited session and a private evidence card for each additional cited session. Each card preserves that session’s ordered citations even after you delete the review. Rejection saves nothing. Older read-only results need a fresh review.

## Check and save a proposal

Open a draft and inspect its citations. PWQ checks the cited line numbers against the exact request. A citation alone cannot establish whether the model interpreted a speaker correctly. Character statements, theories and contradictions remain distinct from unverified findings. The model cannot confirm a fact.

- Edit the title or text, then use the check mark to save the displayed proposal to **private Knowledge**. Use the cross to reject it. Refreshing, closing the view or switching devices discards unsaved edits.
- Suggested classifications, missing actors and highlighted passages also become private Knowledge when approved. In the browser, **Review transcript edit** stages the actor and classification together in the usual editor. **Review highlight** stages the proposed quotation and swatch. Check the result before saving. Saving changes the session revision and invalidates outstanding suggestions for the previous revision. PWQ checks proposed quotations against their cited lines and skips actor suggestions on lines with assigned actors.
- Share or confirm saved material separately. Deleting a review leaves saved material in place.

History shows the twelve most recent runs for your account and session. Up to three reviews can be queued or running per account. A failed step can be retried from the last checkpoint within 24 hours of the initial request, provided the source and permissions are still current. If the source changes, reload and start a new review. Cancelling stops further work. It cannot recall evidence already sent to a model.

## Fund a review

A workspace worker consumes no managed allowance. Its operator covers any provider fees. A personal allowance follows the account across workspaces. An eligible workspace owner can open **Sponsor reviews** in the browser, select campaign roles and save. Members with an eligible role can then choose to draw from the owner's balance. Funding grants no extra permissions. Changing sponsorship can cancel outstanding sponsored requests.

Managed reviews reserve UTF-8 bytes of selected dialogue and the trimmed question, including any matching dialogue from other sessions. The current-session selection count excludes those extra bytes. Repeated instructions and synthesis steps do not consume extra allowance. The server settles the reservation once on success. Failed and cancelled work releases it. Retrying requires sufficient remaining allowance. Removing a completed review does not refund it. Monthly accounting uses UTC. Provider token counts, when available, are separate from this allowance.

### Check your plan

On a managed server, open your avatar menu and choose **Plan and usage**, or open **Preferences → Plan** in the hybrid browser. Check storage, owned campaigns and remaining AI allowances. The page updates when the server confirms your subscription change. If you miss a notification, the open page checks again after two seconds, then less often. Choose the circular arrow (**Refresh**) for an immediate check. Self-hosted users do not need a billing account.

On a managed server, desktop **Preferences → Plan and usage** shows your subscription status, storage, owned campaigns and monthly AI allowances. Check the coverage, trial or cancellation date in UTC. An overdue payment can have a separate grace deadline. Open the browser to update your payment method. If available, it also shows storage by category and the next AI reset time in UTC. Use **Refresh** for a new snapshot or **Back** to resume editing Preferences.

Choose **Manage account in browser** on desktop or **Plan and usage** in Android appearance settings to change your subscription. The browser receives no app credentials. Sign in there if needed and check the account shown before changing your plan.

A lower plan shows **Over limit** with the amount above each proposed allowance and **Not included** for services you would lose. The storage and campaign comparison excludes monthly usage. A downgrade leaves content in place but can block further uploads or creation until you meet the new limits.

Use **Compare plans** to jump to available alternatives without starting checkout. The shortcut appears when the server offers at least one other plan. Compare **Monthly** and **Annual** when both options are available. Prices are for the displayed period. A sandbox offer is for testing only. Use **Upgrade** or **Downgrade** and confirm the final price and selection on Stripe. When the server omits pricing, use **View pricing** or open the offer to check the price before purchase. Existing subscribers can change or cancel their plan through **Manage subscription**. If payment is overdue, choose **Update payment method**. Save or cancel any outstanding preference edits before opening Stripe.

When a provider also meters cost, each managed worker call reserves a maximum cost before receiving a prompt. Reported input and output token counts settle the reservation at the rates in effect when the call started. Retries and synthesis can incur additional costs. A missing usage report can leave a reservation outstanding even if the review failed and its input bytes were released. The displayed amount is budget usage, not a provider invoice.

## Configure workers

For a self-hosted installation, [register a workspace worker](media.md#register-a-worker) and [configure a language model](deploy.md#optional-inference-worker). Use Ollama or an OpenAI-compatible Chat Completions endpoint. Speech jobs and [optional speaker grouping](media.md#optional-speaker-grouping) use separate capabilities. For Discord, prefer [Craig](https://craig.chat/) tracks with verified participant labels over diarisation. Keep existing desktop and microphone array attribution when available.

### Optional managed service

1. Apply the [server migrations](deploy.md#check-and-apply-schema-updates-separately). For each region, generate a separate private token with the prefix `worker_` followed by at least 32 random characters. Set `PWQ_MANAGED_WORKER_TOKEN` and `PWQ_INFERENCE_REGION` on the API replicas serving that region. Keep secrets out of source control.
2. On dedicated language workers, set `PWQ_WORKER_TOKEN` to the matching secret and `PWQ_SERVER_URL` to the HTTPS endpoint pinned to those replicas. Configure the provider on the worker. A regional credential can claim structured reviews for that region across workspaces. It cannot browse campaigns, fetch recordings or take arbitrary **Jobs** prompts.
3. [Grant an allowance](operations.md#managed-intelligence-allowances) to an eligible account with the same region. Renew or retire it when membership changes. PWQ includes operator commands for this step. Payment processing and automatic subscription renewal are external.
4. Check a synthetic review before enabling the service. Verify the worker and provider are in the intended region. Regional routing alone places no constraints on where a provider processes data or where PostgreSQL is replicated.

The base Compose configuration leaves managed service settings unset. To pass them through to the server, include this additional Compose file when starting the stack. Supply both variables from your deployment environment.

```yaml
services:
  server:
    environment:
      PWQ_INFERENCE_REGION: ${PWQ_INFERENCE_REGION:?Set the inference region}
      PWQ_MANAGED_WORKER_TOKEN: ${PWQ_MANAGED_WORKER_TOKEN:?Set the regional worker secret}
```

### Capacity and recovery

A review accepts up to 32,768 lines, 4 MiB of source text including the question and 512 initial batches. Each prompt fits within 16 KiB and cites at most 128 lines. Make sure at least one matching worker advertises this much prompt capacity after reserving space for output. Oversized rows require a smaller selection or a transcript split.

PostgreSQL holds queued prompts, checkpoints and private draft decisions. One worker leases one step at a time, renewing a two-minute lease every 30 seconds. Successful steps discard the consumed prompt. A lost lease can be retried without starting the whole review again. Questions get priority alongside jobs waiting at least a minute. If a run stays queued, check the region, worker capability and prompt budget. See [inference benchmarks](../development/inference.md) for reproducible synthetic workloads.

### Per-member sponsorship and model routing

In **Sessions → Campaign intelligence**, a workspace owner with an active allowance can set a monthly limit for an individual member. Choose this campaign or the workspace. An explicit campaign limit takes precedence over the workspace default. Set zero to block funding. Changing the limit cancels pending sponsored requests for the affected scope. An allowance never grants access to a restricted session, raw recording or another player's drafts.

Usage counts source bytes in UTC calendar months. The service checks the payer’s remaining credit and the individual limit in the same transaction. Workspace limits count that member’s sponsored work across the workspace. The payer’s overall limit applies across workspaces. A player can use sponsored processing only with the necessary transcript, copying and edit permissions. They cannot submit arbitrary worker jobs.

For a self-hosted server offering a choice of managed models, set `PWQ_MANAGED_MODELS` on every API replica to a comma-separated list of public aliases. Set `PWQ_LLM_MODEL_LABEL` on each corresponding regional worker. An explicit choice waits for a matching worker. Leave the list unset for automatic dispatch. A managed entitlement provider supplies its own model catalogue and ignores this alias list. Avoid advertising absent workers.

## Check the evidence contract offline

Run `cargo test --locked -p quill_intelligence --test quality_v1 -- --nocapture` from the checkout. This synthetic replay checks the complete evidence payload and fails if local identifiers, private metadata or original spellings escape into it. Four reference answers exercise names, missing speakers, conflicting testimony and actor suggestions. Four invalid replies exercise citation bounds, existing actors, fabricated quotations and claims of certainty.

The report counts reference answers retained with the expected wording, classification, uncertainty and ordered citations. The grounded answer rate divides that count by the positive cases. Precision divides it by all accepted proposals. The token estimate assumes four bytes per token. Replay time measures local planning and parsing. No provider is called or billed. A passing replay cannot establish the factual accuracy or latency of a live model. A fabricated interpretation can still cite a real line. Review the evidence before saving.
