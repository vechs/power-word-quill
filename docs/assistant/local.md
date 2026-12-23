# Local inference servers

Use automatic offline excerpts during play to keep memory use low. For local Ask, Review Queue and session notes, start a server on `127.0.0.1`, choose it under **Settings → Assistant**, enter its model ID and save. Each server has its own **Local model port**. Changing this field tells Power Word Quill where to connect. Configure the server itself to listen on the same port.

| Provider | Default port | Setup |
| --- | ---: | --- |
| [Ollama](https://docs.ollama.com/faq) | `11434` | Install a local model with `ollama pull qwen3:1.7b`. Choose `qwen3:1.7b` in the app. |
| [llama.cpp](https://github.com/ggml-org/llama.cpp/blob/master/tools/server/README.md) | `8080` | Start `llama-server` with your GGUF model. Use its model ID or the alias you set with `--alias`. |
| [vLLM](https://docs.vllm.ai/en/latest/serving/online_serving/) | `8000` | For example, run `vllm serve Qwen/Qwen3-1.7B --host 127.0.0.1` and use `Qwen/Qwen3-1.7B`. |

Use a trusted local server. Power Word Quill sends no provider key, bypasses proxies and follows no redirects for local inference. It checks Ollama for local GGUF weights or matches the model ID against `/v1/models` on llama.cpp and vLLM before sending dialogue. If the server or model lacks tool calling, set **Tool calls per question** to **0**.

Local inference shares memory and GPU resources with Whisper. The Ollama adapter requests one inference at a time, two CPU threads, a 4,096-token context, up to 768 output tokens, thinking off and immediate unloading. Local reviews batch up to 12 entries. When capture is idle, **Chapters** offers generation with the selected local model, defaulting to Ollama when Assistant uses a cloud provider. Long sessions use a sample of relevant excerpts. Check the linked evidence before relying on the results.

The desktop [MCP listener](mcp.md) defaults to 8800 and runs independently of these inference servers.
