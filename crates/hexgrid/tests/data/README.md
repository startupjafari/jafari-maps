Эталоны проекта [uber/h3](https://github.com/uber/h3), v4.6.0, `tests/inputfiles`; Copyright 2017-2021 Uber Technologies, Inc., Apache License 2.0. Изменено: выбрана часть строк, записано по одной ячейке в строке.

- `centers.txt` — индекс, широта, долгота середины: `res00ic`, `res01ic`.
- `points.txt` — индекс, широта, долгота точки в ячейке: `rand05centers`…`rand15centers`, `bc05r15centers` (в первых, вопреки имени, не середины).
- `outlines.txt` — индекс и вершины `широта,долгота` против часовой стрелки: `res00cells`, `res01cells`, `bc05r08cells`, `bc14r09cells`, `rand05cells`…`rand15cells`; все 12 пятиугольников разрешений 0 и 1.
- `indexes.txt` — индекс, разрешение, пятиугольник ли это, ячейка ли это: `inspection/curated.jsonl`, `inspection/cells.jsonl` (коммит `41ee4ef`, 2026).
