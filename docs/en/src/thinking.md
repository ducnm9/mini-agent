# Thinking level

Reasoning models (like qwen4) think before answering. More thinking is more accurate but
slower.

| Level | When |
|---|---|
| `none` | fastest, **often wrong** when reasoning is needed |
| `low` | **recommended for everyday work**: reading / editing / running commands |
| `medium` | close to the model's own default |
| `high` | hard bugs, design work |
| `default` | send nothing, let the model choose |

Change it any time with `/think high` (or `/think` to pick from a list). The thinking is
shown dimmed after `💭`; `/think hide` hides it. It is not kept in the history, so it does
not fill the context.
