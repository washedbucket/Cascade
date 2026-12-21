# Cascade API Providers

Cascade supports local models and remote model APIs through one provider abstraction.

Supported provider kinds are OpenAI, OpenAI-compatible, Anthropic and Ollama.

API credentials are referenced by environment variable name and are not written to Cascade configuration files.

Examples:

```bash
export OPENAI_API_KEY=...
cascade api use openai --model gpt-5.6-luna
cascade api test openai
cascade api models openai
cascade api ask openai --model gpt-5.6-luna "hello"
```

Custom OpenAI-compatible provider:

```bash
export MY_API_KEY=...
cascade api add my-provider --kind openai-compatible --base-url https://example.com/v1 --api-key-env MY_API_KEY --model my-model
cascade api use my-provider
```

Provider URLs require HTTPS and provider domains are pinned to the configured host. Redirects are limited by the HTTP client and the resolved endpoint is checked before requests are issued.

The provider abstraction intentionally keeps authentication, transport and model identity separate from the local model engine so the same CLI can switch between local and remote models.
