按 **GPT‑6 Astra（`gpt-6-astra`）标准 API 价格**，如果 67.4 亿 Token 中 **90% 是普通输入、10% 是输出**，且每次请求的输入不超过 27.2 万 Token，总费用是 **94,360 美元（约 9.44 万美元）**。实际金额取决于输入、输出和缓存各占多少。[OpenAI API](https://developers.openai.com/api/docs/models/gpt-6-astra?site_locale=en&utm_source=chatgpt.com)

67.4 亿 Token 等于 **6,740 个百万 Token**。按官方单价换算如下。[OpenAI API](https://developers.openai.com/api/docs/models/gpt-6-astra?site_locale=en&utm_source=chatgpt.com)

| 计费情形             | 每百万 Token 单价 | 67.4 亿 Token 总费用 |
| -------------------- | ----------------: | -------------------: |
| 全部为普通输入       |               $10 |              $67,400 |
| 全部为缓存命中输入   |                $1 |               $6,740 |
| 全部按缓存写入价计费 |            $12.50 |              $84,250 |
| 全部为输出           |               $50 |             $337,000 |

**长上下文按单次请求判断。** 如果某次请求的输入超过 27.2 万 Token，该请求的全部输入和缓存按上表的 2 倍计费，全部输出按 1.5 倍计费。[OpenAI API](https://developers.openai.com/api/docs/models/gpt-6-astra?site_locale=en&utm_source=chatgpt.com)
