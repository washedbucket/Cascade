# Cascade Mini: the built-in trainable agent model

Cascade Mini is a small agent model that Cascade trains on ymy own computer, from nothing, and then runs in an agent loop in the style of [MiniAGI](https://github.com/muellerberndt/mini-agi): think, run one command, read the result, repeat until done.

MiniAGI drives a hosted model through prompts. Cascade Mini is a model of its own: it learns the step format from training data, is saved as an ordinary GGUF file, and the engine opens it like any other model (chat, `cascade run`, the desktop and the API all work with it).

## Train it

```text
cascade train agent --output models/cascade-mini.gguf
```

| Option | Default | Meaning |
| --- | --- | --- |
| `--size tiny\|small\|base` | `tiny` | About 3M, 15M or 40M parameters (Llama layout, tied embeddings) |
| `--episodes N` | 2000 | Generated agent conversations |
| `--data file.jsonl` | none | Ymy own conversations added to the generated ones (`messages`, `prompt`/`completion` or `text` lines) |
| `--vocab N` | 2048 | Size of the vocabulary learned from the data |
| `--epochs N`, `--learning-rate`, `--max-len` | 2, 0.001, 512 | Training schedule |
| `--dataset-only` | off | Only write the generated dataset next to the output |

Nothing needs to be downloaded. Training generates the episodes, learns a byte-level BPE vocabulary from them (every byte is a token, so no text is ever unknown; `<|im_start|>`, `<|im_end|>` and `<|endoftext|>` are added for the chat format), and trains the model with Cascade's trainer, saving the weights as it goes. The desktop starts the same job with the `train_agent` command.

On this 4-core cloud machine the tiny model with 1500 episodes trained one epoch (410 steps) in about 4 minutes at about 5,000 tokens a second, the loss falling from 7.55 to about 0.46.

The same trainer can now build any model from just a dataset: in a `CreateJob` (or `cascade train create job.json`), leave `tokenizer` empty to learn a vocabulary from the data, or point it at a GGUF model, a Hugging Face folder or a `tokenizer.json`.

## Run it

```text
cascade agent run models/cascade-mini.gguf "What is 128 * 46?"
cascade agent run models/cascade-mini.gguf "Create a file called notes.txt that says hello" --allow-write
```

Each step the model answers in this form:

```text
THOUGHT: what it thinks and plans
COMMAND: one command
ARG: the argument
```

| Command | What it does | Needs |
| --- | --- | --- |
| `calculate` | Exact arithmetic with `+ - * / % ^` and parentheses | nothing |
| `read_file`, `list_files` | Read a file or list a folder inside the workspace | nothing |
| `write_file` | Create or replace a workspace file (path, new line, content) | `--allow-write` |
| `run_command` | Run a program with arguments in Cascade's sandbox, with no shell | `--allow-run` |
| `web_search` | Search under the workspace network policy | `--allow-web` |
| `remember` | Keep a note that stays in every later prompt | nothing |
| `done` | The final answer | nothing |

Cascade asks before every write, program or search unless `--yes` is given. Paths are confined to the workspace and Cascade's protected files stay protected. `run_command` goes through the same sandbox as the assistant, which refuses shells and interpreters. That is why there is `calculate` where MiniAGI runs Python: arbitrary code is not something Cascade runs without a sandbox that allows it.

Like MiniAGI's summarized memory, the loop keeps the last six steps in full and folds older ones into a one-line-per-step memory, shrinking further if the context would overflow. `--steps`, `--context` and `--temperature` adjust the loop.

## What to expect

A model this small learns the step format and the patterns it was trained on: arithmetic through the calculator, reading, listing and writing files, counting lines with `wc`, looking things up, recovering from a wrong file name and remembering notes. It is not a general assistant. Train with more episodes, a larger size, or ymy own conversations in `--data` to teach it ymy own tasks.
