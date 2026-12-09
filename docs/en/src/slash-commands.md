# Slash commands

Type `/` then **Tab** for a menu with descriptions.

| Command | Does |
|---|---|
| `/model` | open the list of models on the server (↑↓, Enter picks, Esc cancels, type to filter) |
| `/model <name>` | switch model right away |
| `/think` | open the list of thinking levels |
| `/think low` · `none` · `medium` · `high` · `default` | set the thinking level |
| `/think hide` · `/think show` | hide / show what the model is thinking |
| `/compact` | replace the conversation with progress notes — frees context, keeps the thread |
| `/clear` | clear the conversation and start over |
| `/jobs` | list background processes |
| `/jobs log <id>` | show the last lines of a job's output |
| `/jobs stop <id>` · `/jobs stop all` | stop one / all jobs |
| `/img <image> <question>` | attach an image (or just drag and drop it) |
| `/tools` | list the agent's tools |
| `/yolo` | turn approve-everything on / off |
| `/provider [name]` | switch provider (base URL, model and key together); no argument lists them |
| `/base <url>` | switch server address |
| `/help` · `/quit` | help · exit |

The `/model` list comes from the server; with LM Studio it shows which models have vision,
which are loaded, and their context size. Picking a model that isn't loaded makes LM Studio
load it on your next message — that one will be slow.
