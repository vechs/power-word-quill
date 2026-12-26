# Local inference servers

For local Ask, Review Queue and session notes, start a server on `127.0.0.1`, choose it under **Settings → Assistant**, enter its model ID and save. Each server has its own **Local model port**. Changing this field tells Power Word Quill where to connect. Configure the server itself to listen on the same port.

| Provider | Default port | Setup |
| --- | ---: | --- |
| [Ollama](https://docs.ollama.com/faq) | `11434` | Install a local model with `ollama pull qwen3:1.7b`. Choose `qwen3:1.7b` in the app. |
| [llama.cpp](https://github.com/ggml-org/llama.cpp/blob/master/tools/server/README.md) | `8080` | Start `llama-server` with your GGUF model. Use its model ID or the alias you set with `--alias`. |
| [vLLM](https://docs.vllm.ai/en/latest/serving/online_serving/) | `8000` | For example, run `vllm serve Qwen/Qwen3-1.7B --host 127.0.0.1` and use `Qwen/Qwen3-1.7B`. |

When asking about [approved notes](overview.md#include-individual-notes), include the entry title and a short phrase to search for. PWQ gives local models 2,200 bytes of tool results per question. A note search page leaves room for one page of supporting text. More calls may run out of space. Narrow the question if a model reports incomplete results.

Use a trusted local server. Power Word Quill sends no provider key, bypasses proxies and follows no redirects for local inference. It checks Ollama for local GGUF weights or matches the model ID against `/v1/models` on llama.cpp and vLLM before sending dialogue. If the server or model lacks tool calling, set **Tool calls per question** to **0**.

Local inference shares memory and GPU resources with Whisper. The Ollama adapter requests one inference at a time, two CPU threads, a 4,096-token context, up to 768 output tokens, thinking off and immediate unloading. Local reviews batch up to 12 entries. [Curate](../guide/knowledge.md) uses the configured Assistant provider and model. Choose a local provider before starting the review to keep the session on your machine. The model must return structured JSON with valid citations.

The desktop [MCP listener](mcp.md) defaults to 8800 and runs independently of these inference servers.
