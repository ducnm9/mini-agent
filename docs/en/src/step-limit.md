# Step limit and reports

Each time the agent asks the model is one *step*. By default a turn has at most 30 steps.
When it reaches the limit:

```
? Đã chạy 30 bước mà chưa xong. Chạy tiếp thêm 30 bước? [Y/n]
  (30 steps done and not finished. Run 30 more? [Y/n])
```

- **Enter** — run 30 more steps.
- **`n`** — stop and have the model **write a report**: what is done, what is not, what it
  would do next. Type `continue` and it carries on from there.
- **Esc Esc** — stop now, no report.

Change the limit with `"max_steps": 50` in the config.
