import { useState } from "react"
import { Choice } from "../parts/Choice"
import { Icon } from "../parts/icons"
import { Toggle } from "../parts/Toggle"
import type { Question, QuestionKind } from "./api"
import { hasOptions } from "./draft"
import { Field } from "./Offers"
import { w } from "./words"

const KINDS: QuestionKind[] = ["short", "long", "number", "phone", "date", "one", "many", "check"]

export function Questions({ questions, onChange }: { questions: Question[]; onChange: (questions: Question[]) => void }) {
  const [open, setOpen] = useState<string>()
  const change = (id: string, part: Partial<Question>) => onChange(questions.map((one) => (one.id === id ? { ...one, ...part } : one)))
  const swap = (i: number, by: 1 | -1) => {
    const next = [...questions]
    ;[next[i], next[i + by]] = [next[i + by], next[i]]
    onChange(next)
  }
  return (
    <section aria-label={w.questions} className="mt-4">
      <h4 className="font-semibold">{w.questions}</h4>
      <p className="mt-0.5 mb-3 leading-relaxed text-mute">{w.questionsText} {w.healthText}</p>
      <ul className="flex flex-col gap-2">
        {questions.map((one, i) => {
          const name = one.label.trim() || w.newQuestion
          return (
            <li key={one.id} className="rounded-xl border border-line">
              <div className="flex items-center gap-0.5 p-1.5">
                <button type="button" aria-expanded={open === one.id} onClick={() => setOpen(open === one.id ? undefined : one.id)} className="min-w-0 flex-1 rounded-[7px] px-2 py-1 text-left hover:bg-hover">
                  <span className="block truncate font-medium">{name}</span>
                  <span className="block truncate text-mute">{[w.questionKinds[one.kind], one.required && w.required].filter(Boolean).join(" · ")}</span>
                </button>
                <button type="button" aria-label={w.moveUp(name)} title={w.moveUp(name)} disabled={i === 0} onClick={() => swap(i, -1)} className="icon-button disabled:opacity-30"><span className="rotate-180"><Icon name="down" /></span></button>
                <button type="button" aria-label={w.moveDown(name)} title={w.moveDown(name)} disabled={i === questions.length - 1} onClick={() => swap(i, 1)} className="icon-button disabled:opacity-30"><Icon name="down" /></button>
                <button type="button" aria-label={w.removeQuestion(name)} title={w.removeQuestion(name)} onClick={() => onChange(questions.filter(({ id }) => id !== one.id))} className="icon-button"><Icon name="trash" /></button>
              </div>
              {open === one.id && (
                <div className="border-t border-line px-3.5 pt-3 pb-1">
                  <Field label={w.question}><input autoFocus={!one.label} value={one.label} maxLength={500} onChange={(event) => change(one.id, { label: event.target.value })} className="field" /></Field>
                  <div className="mb-3 flex items-end gap-4">
                    <div className="flex-1"><span className="mb-1 block font-medium">{w.questionKind}</span><Choice label={w.questionKind} value={one.kind} items={KINDS.map((kind) => ({ value: kind, label: w.questionKinds[kind] }))} onChange={(kind) => change(one.id, { kind: kind as QuestionKind })} /></div>
                    <label className="flex h-7.5 items-center gap-2 phone:h-10">{w.required}<Toggle label={w.required} checked={one.required} onChange={(required) => change(one.id, { required })} /></label>
                  </div>
                  {hasOptions(one) && <Field label={w.options}><textarea rows={Math.min(Math.max(one.options.length + 1, 3), 10)} value={one.options.join("\n")} onChange={(event) => change(one.id, { options: event.target.value.split("\n") })} className="field h-auto resize-none py-1.5" /></Field>}
                  <Field label={w.hint}><input value={one.hint} maxLength={500} onChange={(event) => change(one.id, { hint: event.target.value })} className="field" /></Field>
                </div>
              )}
            </li>
          )
        })}
      </ul>
      {questions.length < 30 && (
        <button
          type="button" className="button mt-2 bg-side"
          onClick={() => {
            const id = crypto.randomUUID()
            onChange([...questions, { id, label: "", hint: "", kind: "short", required: false, options: [] }])
            setOpen(id)
          }}
        >
          <Icon name="plus" />{w.addQuestion}
        </button>
      )}
    </section>
  )
}
