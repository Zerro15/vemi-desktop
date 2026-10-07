# Как работать в vemi-desktop

Если вы здесь впервые, начните с [START_HERE.md](START_HERE.md), текущий статус смотрите
в [CURRENT_STATE.md](CURRENT_STATE.md), а термины — в [GLOSSARY.md](GLOSSARY.md).

## Путь от Issue до готового изменения

Issue → понять задачу → branch от актуального main → изменение → локальные проверки
→ commit → push → PR → CI → review → исправления → merge → Issue Done.
Пример обычной ветки: feature/11-vault-recovery.

1. Откройте Issue, прочитайте зависимости и проверьте, что задача не заблокирована.
2. Прочитайте START_HERE.md и нужный участок глубоких docs; спросите в Issue, если scope неясен.
3. Меняйте только согласованный scope и запустите перечисленные в Issue проверки.
4. В PR укажите Issue, изменённые части, команды и реальные результаты.
5. Исправьте замечания review; после merge закройте Issue с кратким подтверждением.

Для помощи AI-инструментом (ChatGPT/Codex/Claude/Copilot/Cursor) передайте Issue, repository и branch; попросите сначала читать
START_HERE.md и AGENTS.md, не расширять scope, выполнить проверки и перечислить файлы.
Label codex-task или human-task сам по себе не поручает Codex реализацию.

GitHub Issue задаёт результат, ответственного, зависимости и проверку. Project показывает
состояние. Итоги согласования с Гришей записываются в Issue, а не остаются только в чате.

```text
main → feature/<issue>-short-name → PR → review → CI → merge
```

Для исправлений допустим `fix/`, для процесса — `chore/`, для Codex — `PROG/`.
Новые обычные ветки имеют общего предка с main. Orphan branches для разработки не создавать.
Обновить main и проверить status перед работой; сохранить чужие правки.

## PR и состояние задач

- Сначала согласовать scope Issue. `human-task` остаётся человеку; Codex помогает и review,
  а полную реализацию делает только по прямому поручению Богдана.
- Делать небольшие логичные, по возможности вертикальные PR с проверяемым результатом.
- PR на русском: Issue, изменение, проверки, ограничения. `Refs #N` для этапа,
  `Closes #N` только когда все критерии готовы. Ссылки на другой repo — полные URL.
- Статусы: Бэклог → Можно брать → В работе → На проверке → Готово.
  Done только после merge, validation и выполнения критериев. CI сам по себе не разрешает merge.
- Merge — после review и решения Богдана. Проверки описаны в [ci-plan.md](docs/ci-plan.md).
  Rust/UI/native CI реальный; native offline smoke сохраняет отдельные evidence.
- Не использовать force push, `git reset --hard`, `git clean` и не отправлять секреты в Git.

## Источник M0 и авторство

`import/grisha-m0` сохраняет исходный commit `065cee9fa0a898eef5a5d32a344386d9ba3ddf07`,
его родителей, авторство и все файлы. Эту ветку не менять, не удалять и не merge в main.
Её сохранение не означает принятие всех исходных продуктовых решений.

После согласования domain model переносить части отдельными PR: foundations,
SQLite/storage, app/use-cases, contract/bindings, tests/CLI. Указывать provenance
(исходный commit и пути). Сохранять авторство Гриши: перенос его работы оформлять с
исходным Author, при совместной адаптации — с согласованным `Co-authored-by`.
Не переносить Task/Event/Note, Telegram/Google/relay или другую доменную логику
автоматически. Нужны решение в design Issue и прямое поручение Богдана.
Для #1–#4 Богдан дал это поручение 2026-10-02; решения записаны в architecture.md.

## Авторство и AI-инструменты

AI-ассистент — инструмент, а не автор commit. Это правило одинаково для ChatGPT, Codex,
Claude, Copilot, Cursor и других агентов.

Перед первым commit в новой branch/worktree проверить:

```bash
git config --get user.name
git config --get user.email
```

Для работы Богдана / `Zerro15`, если repo-local identity отсутствует или неверна:

```bash
git config user.name "Bogdan"
git config user.email "115889923+Zerro15@users.noreply.github.com"
```

Не менять `--global` конфиг без прямой просьбы. Для другого участника сохранять его
собственные `user.name` / `user.email`; никогда автоматически не подменять их на Богдана.
Если identity отсутствует или непонятно, кто отвечает за изменение, остановиться до commit
и уточнить у человека.

Не добавлять AI-attribution вроде `Co-authored-by: ChatGPT`, `Co-authored-by: Codex`,
`Generated-by: ...` или аналогичные trailers. Настоящих человеческих соавторов и
историческое авторство не стирать. Bot-native review/comment/check может оставаться от bot:
не имитировать человека через API. Для code/docs commits предпочитать обычный
`git commit` + `git push` с human identity, если API записал бы автором bot/service account.

