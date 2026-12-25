import { Dialog, DialogBackdrop, DialogClose, DialogContent, DialogDescription, DialogTitle, DialogTrigger } from "@ui-sdk/react/dialog"
import { useEffect, useRef, useState } from "react"
import type { Failure } from "../api"
import { format, locale } from "../i18n"
import { Choice, Swatch } from "../parts/Choice"
import { Icon } from "../parts/icons"
import { Row } from "../parts/Preferences"
import type { Store } from "../store"
import type { Setup } from "./api"
import { tauri } from "../shell"
import { AddressInput, type Part, siteOf } from "./Bookings"
import { isSlug, slugOf } from "./hours"
import { Field } from "./Offers"
import { Farewell, isOpen, partyOf } from "./HandOver"
import { Alert, kindOf, popup, problemOf, useSubmit } from "./submit"
import { type Chosen, invitationLink, type Member, type Role, type TeamCommand, type TeamView } from "./team"
import { copyLink, w } from "./words"

const ROLES: Role[] = ["admin", "member"]
const roles = () => ROLES.map((value) => ({ value, label: w.team.roles[value] }))
export function NewTeam({ store, name, onFounded }: { store: Store; name?: string; onFounded: (id: string) => void }) {
  const [team, setTeam] = useState("")
  const [own, setOwn] = useState(name ?? "")
  const { busy, error, submit } = useSubmit()
  return (
    <form
      noValidate className="max-w-105 pt-6"
      onSubmit={submit(async () => {
        if (!team.trim() || !own.trim()) return w.nameMissing
        try {
          onFounded((await store.foundTeam(team.trim(), own.trim())).id)
        } catch (failure) {
          return problemOf(kindOf(failure))
        }
      })}
    >
      <h2 className="text-xl font-semibold tracking-tight">{w.team.create}</h2>
      <p className="mt-1.5 mb-5 leading-relaxed text-mute">{w.team.createText}</p>
      <Field label={w.team.name} text={w.team.nameText}><input value={team} maxLength={60} onChange={(event) => setTeam(event.target.value)} className="field" /></Field>
      <Field label={w.pageName} text={w.team.ownNameText}><input value={own} maxLength={60} autoComplete="name" onChange={(event) => setOwn(event.target.value)} className="field" /></Field>
      <Alert text={error} />
      <button type="submit" disabled={busy} className="button primary mt-3">{w.team.createButton}</button>
    </form>
  )
}

/** The address of the team, and what it is called. */
export function TeamPage({ setup, run, manage, onExport, onMessage }: Part & { manage: (command: TeamCommand) => Promise<TeamView>; onExport?: () => Promise<void> }) {
  const { team, page } = setup.team!
  const [name, setName] = useState(team.name)
  /** What the form started from. Someone else may give it a new name meanwhile. */
  const known = useRef(team.name)
  const [handle, setHandle] = useState(page?.handle ?? slugOf(team.name))
  const { busy, error, submit } = useSubmit()
  const link = page && `${siteOf(setup)}/b/${page.handle}`
  return (
    <form
      noValidate className="max-w-150"
      onSubmit={submit(async () => {
        if (!name.trim()) return w.nameMissing
        if (!isSlug(handle) || handle.length < 3) return w.handleWrong
        if (name.trim() !== known.current) {
          const failure = await manage({ action: "rename", name: name.trim() }).then(() => undefined, kindOf)
          if (failure) return problemOf(failure)
          known.current = name.trim()
        }
        const failure = await run({ action: "savePage", page: { handle, name: name.trim(), ignored: [], notify: true, lang: locale }, tz: "", hours: "" })
        if (failure) return failure === "stale" ? w.handleTaken : w.failed
        onMessage(w.saved)
      })}
    >
      {link ? (
        <div className="mb-6 flex items-center gap-1.5 rounded-[10px] bg-side p-2 pl-3 phone:flex-wrap">
          <span className="min-w-0 flex-1 truncate font-medium select-text phone:basis-full phone:py-1.5">{link.replace(/^https?:\/\//, "")}</span>
          <button type="button" onClick={() => void copyLink(link, onMessage)} className="button phone:-ml-2"><Icon name="copy" />{w.copyLink}</button>
          {!tauri && <a href={link} target="_blank" rel="noopener" className="button">{w.openPage}</a>}
        </div>
      ) : <p className="mb-5 leading-relaxed text-mute">{w.team.pageText}</p>}
      <Field label={w.team.name} text={w.team.nameText}><input value={name} maxLength={60} onChange={(event) => setName(event.target.value)} className="field max-w-90" /></Field>
      <Field label={w.handle} text={!page || handle === page.handle ? w.handleText : w.handleChanged}><AddressInput label={w.handle} prefix={`${siteOf(setup)}/b/`} value={handle} onChange={setHandle} /></Field>
      <Alert text={error} />
      <button type="submit" disabled={busy} className="button primary mt-3">{page ? w.save : w.startButton}</button>
      {onExport && <div className="mt-8 border-t border-line"><Row title={w.team.export} text={w.team.exportText}><button type="button" onClick={() => void onExport().catch(() => onMessage(w.failed))} className="button bg-side">{w.team.exportButton}</button></Row></div>}
    </form>
  )
}

type PeopleProps = Part & { store: Store; own: Setup; onSit: (seat: Chosen) => Promise<Failure | undefined>; manage: (command: TeamCommand) => Promise<TeamView>; onHours: () => void; onLeft: () => void }

export function People({ setup, state, own, store, onSit, manage, onHours, onLeft, takers, onMessage }: PeopleProps) {
  const { team, people, seat } = setup.team!
  const admin = team.role === "admin"
  const [view, setView] = useState<TeamView>()
  const [sitting, setSitting] = useState(false)
  const [going, setGoing] = useState<Member>()
  // Someone joined, left or got another role whenever the people of the setup change too.
  useEffect(() => {
    let current = true
    store.team(team.id).then((next) => current && setView(next), () => current && onMessage(w.failed))
    return () => void (current = false)
  }, [store, team.id, setup])
  const change = async (command: TeamCommand) => {
    try {
      setView(await manage(command))
    } catch (failure) {
      onMessage(kindOf(failure) === "invalid" ? w.team.lastAdmin : w.failed)
    }
  }
  const sit = async (next: Partial<Chosen>) => {
    setSitting(true)
    // A calendar that takes no changes any more would keep the hours from being saved too.
    if (await onSit({ scheduleId: seat.scheduleId, calendarId: target ? seat.calendarId : null, ...next })) onMessage(w.failed)
    setSitting(false)
  }
  const writable = [...state.calendars.values()].filter((one) => !one.readOnly)
  const me = view?.members.find(({ you }) => you)
  const alone = me?.role === "admin" && !view!.members.some(({ you, role }) => !you && role === "admin")
  const hours = own.schedules.some(({ id }) => id === seat.scheduleId)
  const target = writable.some(({ id }) => id === seat.calendarId)
  return (
    <>
      <section aria-label={w.team.yours} className="mb-8 max-w-170 rounded-xl border border-line px-4 py-2">
        <h3 className="pt-2 font-semibold">{w.team.yours}</h3>
        <p className="mb-1 text-mute">{w.team.yoursText}</p>
        <Row title={w.schedule}>
          {own.schedules.length ? (
            <span className="w-56 phone:w-full"><Choice label={w.schedule} disabled={sitting} value={hours ? seat.scheduleId! : ""} items={[...(hours ? [] : [{ value: "", label: w.team.choose }]), ...own.schedules.map(({ id, name }) => ({ value: id, label: name }))]} onChange={(scheduleId) => void sit({ scheduleId })} /></span>
          ) : <button type="button" onClick={onHours} className="button bg-side">{w.newSchedule}</button>}
        </Row>
        <Row title={w.calendar}>
          <span className="w-56 phone:w-full"><Choice label={w.calendar} disabled={sitting} value={target ? seat.calendarId! : ""} items={[...(target ? [] : [{ value: "", label: w.noCalendar }]), ...writable.map(({ id, name, color }) => ({ value: id, label: name, mark: <Swatch color={color} /> }))]} onChange={(calendarId) => void sit({ calendarId })} /></span>
        </Row>
      </section>
      <div className="mb-1 flex max-w-250 items-center gap-4"><h3 className="flex-1 font-semibold">{w.team.people}</h3>{admin && <Invite setup={setup} manage={manage} onDone={setView} onMessage={onMessage} />}</div>
      <ul className="max-w-250">
        {(view?.members ?? []).map((one) => {
          const problems = people.find(({ id }) => id === one.id)?.problems ?? []
          return (
            <li key={one.id} className="flex min-h-14 items-center gap-4 border-t border-line py-2.5 phone:flex-wrap phone:gap-y-2">
              <div className="min-w-0 flex-1 phone:basis-full">
                <div className="truncate font-medium">{one.name}{one.you && <span className="font-normal text-mute"> ({w.team.you})</span>}</div>
                {one.email && <div className="truncate text-mute">{one.email}</div>}
              </div>
              {(admin || one.you) && <div className={`w-56 phone:flex-1 ${problems.length ? "text-danger" : "text-mute"}`}>{problems.length ? problems.map((problem) => w.team.problems[problem]).join(" ") : w.team.bookable}</div>}
              {admin ? <span className="w-36"><Choice label={w.team.roleOf(one.name)} value={one.role} items={roles()} onChange={(role) => role !== one.role && void change({ action: "setRole", id: one.id, role: role as Role })} /></span> : <span className="w-36 text-mute">{w.team.roles[one.role]}</span>}
              {admin && !one.you && (
                <button type="button" aria-label={w.team.removeNamed(one.name)} title={w.team.removeNamed(one.name)} className="icon-button" onClick={() => setGoing(one)}><Icon name="trash" /></button>
              )}
              {admin && one.you && <span className="w-7.5 phone:hidden" />}
            </li>
          )
        })}
        {(view?.invitations ?? []).map((one) => (
          <li key={one.id} className="flex min-h-14 items-center gap-4 border-t border-line py-2.5 phone:flex-wrap phone:gap-y-2">
            <div className="min-w-0 flex-1 phone:basis-full"><div className="truncate font-medium">{one.email}</div><div className={one.undelivered ? "text-danger" : "text-mute"}>{one.undelivered ? w.undelivered : w.team.invitedUntil(format(one.expires.slice(0, 10), { day: "numeric", month: "long" }))}</div></div>
            <span className="text-mute">{w.team.roles[one.role]}</span>
            <button type="button" onClick={() => void change({ action: "withdraw", id: one.id })} className="button bg-side">{w.team.withdraw}</button>
          </li>
        ))}
      </ul>
      {me && <div className="mt-6"><button type="button" onClick={() => (alone ? onMessage(w.team.lastAdmin) : setGoing(me))} className="button bg-side">{w.team.leave}</button></div>}
      {going && (
        <Farewell
          person={going} ask={takers} bookings={setup.bookings.filter(isOpen).flatMap((one) => partyOf(one).flatMap(({ id, hostId }) => (hostId !== going.id ? [] : id === one.id ? one : { ...one, id, leadId: one.id })))} onClose={() => setGoing(undefined)}
          onGo={async (open) => {
            const next = await manage(going.you ? { action: "leave", open } : { action: "remove", id: going.id, open })
            if (!going.you) setView(next)
            setGoing(undefined)
            if (going.you) onLeft()
          }}
        />
      )}
    </>
  )
}

function Invite({ setup, manage, onDone, onMessage }: Pick<PeopleProps, "setup" | "manage" | "onMessage"> & { onDone: (view: TeamView) => void }) {
  const [open, setOpen] = useState(false)
  const [email, setEmail] = useState("")
  const [role, setRole] = useState<Role>("member")
  const [link, setLink] = useState<string>()
  const { busy, error, submit } = useSubmit()
  return (
    <Dialog
      open={open}
      onOpenChange={(next) => {
        setOpen(next)
        if (!next) return
        setEmail("")
        setRole("member")
        setLink(undefined)
      }}
    >
      <DialogTrigger type="button" className="button primary"><Icon name="plus" />{w.team.invite}</DialogTrigger>
      <DialogBackdrop className="fixed inset-0 z-30 bg-scrim" />
      <DialogContent className={popup}>
        <DialogTitle className="text-[15px] font-semibold">{w.team.inviteTitle}</DialogTitle>
        <DialogDescription className="mt-1 mb-4 text-mute">{link ? (setup.mail ? w.team.invitedMail(email.trim()) : w.team.invitedLink(email.trim())) : w.team.inviteText}</DialogDescription>
        {link ? (
          <>
            <button type="button" onClick={() => void copyLink(link, onMessage)} className="button bg-side"><Icon name="copy" />{w.copyLink}</button>
            <div className="mt-4 flex justify-end"><DialogClose className="button primary">{w.team.close}</DialogClose></div>
          </>
        ) : (
          <form
            noValidate
            onSubmit={submit(async () => {
              if (!/^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(email.trim())) return w.emailWrong
              try {
                const view = await manage({ action: "invite", email: email.trim(), role, lang: locale })
                onDone(view)
                setLink(invitationLink(setup.site, view.key!))
              } catch (failure) {
                return kindOf(failure) === "invalid" ? w.emailWrong : problemOf(kindOf(failure))
              }
            })}
          >
            <Field label={w.yourEmail}><input type="email" value={email} maxLength={200} onChange={(event) => setEmail(event.target.value)} className="field" /></Field>
            <Field label={w.team.role} text={w.team.roleTexts[role]}><Choice label={w.team.role} value={role} items={roles()} onChange={(next) => setRole(next as Role)} /></Field>
            <Alert text={error} />
            <div className="mt-4 flex justify-end gap-1.5"><DialogClose className="button">{w.cancel}</DialogClose><button type="submit" disabled={busy} className="button primary">{w.team.invite}</button></div>
          </form>
        )}
      </DialogContent>
    </Dialog>
  )
}
