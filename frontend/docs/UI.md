# Cascade UI

Cascade is interface-first. The normal user path is `cascade` followed by model, chat, mode, API, settings, and tools screens.

## Home

The home screen exposes continue, new chat, model selection, mode selection, API providers, settings, extensions, and help.

## Models

Five models are shown per page. Arrow keys move the selection. Left and right change page. Slash opens the command palette. Model cards show size and whether the current machine fits the model in VRAM, RAM, or neither.

## Chats

Sessions are indexed. The UI loads the index instead of parsing every transcript during redraw. Selecting a chat restores its messages and mode.

## Modes

Chat is direct and low-overhead. Code is implementation-first and performance/security focused. Cowork is collaborative execution. Design is decision-driven frontend/product work. Research, Debug, Review, and Ultra are additional built-ins.

## Settings

Effort, thinking, permission mode, autocompact, and network policy are visible in one screen. Settings persist to workspace configuration. Permission bypass requires a second Enter confirmation.

## Command palette

Slash opens a filtered command palette. The palette exposes the same operations available in the interface so users do not need to memorize a command language.

## Performance

The redraw path uses cached model, chat, provider, and hardware data. Expensive model discovery and `nvidia-smi` calls are performed when relevant screens open instead of every frame.
