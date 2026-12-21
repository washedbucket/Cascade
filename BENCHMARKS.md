# Benchmarks

Compared with: Claude Code 2.1.268.

Measured on Windows 11, 12 threads, 32 GB RAM, RTX 4050, with other programs running. Lower is better.

Command line only. The same one-file bug fix, three runs each, same free model (nvidia/nemotron-3-nano-omni-30b-a3b-reasoning) through OpenRouter. Most of the time is the model answering, so seconds vary a lot between runs.

| case | Cascade | Claude Code |
|---|---|---|
| task passed | 3 of 3 | 3 of 3 |
| time, median | 19.0 s | 30.0 s |
| peak RAM, all processes | 18 MB | 352 MB |
| CPU time, median | 1.5 s | 16.6 s |
