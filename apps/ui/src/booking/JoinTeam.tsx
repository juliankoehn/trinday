import { Dialog, DialogBackdrop, DialogClose, DialogContent, DialogDescription, DialogTitle } from "@ui-sdk/react/dialog"
import { useEffect, useState } from "react"
import type { Store } from "../store"
import { Field } from "./Offers"
import { Alert, kindOf, popup, problemOf, useSubmit } from "./submit"
import { dropInvitation, keptInvitation } from "./team"
import { w } from "./words"

/** Asks whoever came with the link of an invitation. */
export function JoinTeam({ store, name, email, onJoined, onMessage }: { store: Store; name?: string; /** Whose account it is. */ email?: string; onJoined: (id: string) => void; onMessage: (text: string) => void }) {
  const [key, setKey] = useState(keptInvitation)
  const [team, setTeam] = useState<string>()
  const [typed, setOwn] = useState<string>()
  const own = typed ?? name ?? ""
  const { busy, error, submit } = useSubmit()
  const drop = () => {
    dropInvitation()
    setKey(undefined)
  }
  useEffect(() => {
    if (!key) return
    let current = true
    store.invitation(key).then(({ team }) => current && setTeam(team), (failure) => {
      if (!current) return
      // Without an answer it is asked again when the page opens the next time.
      if (kindOf(failure) === "unavailable") return onMessage(w.unreachable)
      drop()
      onMessage(w.team.invitationGone)
    })
    return () => void (current = false)
  }, [store, key])
  return (
    <Dialog open={key !== undefined && team !== undefined} onOpenChange={(open) => !open && drop()}>
      <DialogBackdrop className="fixed inset-0 z-30 bg-scrim" />
      <DialogContent className={popup}>
        <DialogTitle className="text-[15px] font-semibold">{w.team.joinTitle(team ?? "")}</DialogTitle>
        <DialogDescription className="mt-1 mb-4 leading-relaxed text-mute">{w.team.joinText}{email && <span className="mt-2 block wrap-anywhere">{w.team.joinAs(email)}</span>}</DialogDescription>
        <form
          noValidate
          onSubmit={submit(async () => {
            if (!own.trim()) return w.nameMissing
            try {
              const { id } = await store.join(key!, own.trim())
              drop()
              onJoined(id)
            } catch (failure) {
              return kindOf(failure) === "notFound" ? w.team.invitationGone : problemOf(kindOf(failure))
            }
          })}
        >
          <Field label={w.pageName} text={w.team.ownNameText}><input value={own} maxLength={60} autoComplete="name" onChange={(event) => setOwn(event.target.value)} className="field" /></Field>
          <Alert text={error} />
          <div className="mt-4 flex justify-end gap-1.5"><DialogClose className="button">{w.team.notNow}</DialogClose><button type="submit" disabled={busy} className="button primary">{w.team.join}</button></div>
        </form>
      </DialogContent>
    </Dialog>
  )
}
