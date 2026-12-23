import { AlertDialog, AlertDialogBackdrop, AlertDialogClose, AlertDialogContent, AlertDialogDescription, AlertDialogTitle, AlertDialogTrigger } from "@ui-sdk/react/alert-dialog"
import { type ReactNode, useEffect, useRef, useState } from "react"
import { t } from "../i18n"
import type { Account, Accounts, SignInFailure } from "../shell"
import { Icon } from "./icons"
import { Row } from "./Preferences"

export type SignInState = { waiting: boolean; error?: string; start: () => void; cancel: () => void }

/** Undefined where nobody can sign in, like in the browser during development. */
export function useSignIn(accounts: Accounts | undefined, onDone: (account: Account) => void): SignInState | undefined {
  const [waiting, setWaiting] = useState(false)
  const [error, setError] = useState<string>()
  // A new attempt ends the one before, which must not end the waiting.
  const turn = useRef(0)
  if (!accounts) return
  return {
    waiting,
    error,
    cancel: accounts.cancel,
    start: () => {
      const mine = ++turn.current
      setWaiting(true)
      setError(undefined)
      accounts.signIn().then(
        (account) => {
          if (mine === turn.current) setWaiting(false)
          onDone(account)
        },
        (reason: SignInFailure) => {
          if (mine !== turn.current) return
          setWaiting(false)
          if (reason !== "cancelled") setError(t.signInFailures[reason] ?? t.signInFailures.failed)
        },
      )
    },
  }
}

const Page = ({ title, text, signIn, children }: { title: string; text: string; signIn?: SignInState; children?: ReactNode }) => (
  <main className="grid h-full place-items-center bg-side p-6">
    <div className="w-88 max-w-full rounded-2xl border border-line bg-paper p-8 text-center shadow-pop">
      <h1 className="text-xl font-semibold tracking-tight">{title}</h1>
      <p role="status" className="mt-1.5 text-balance text-mute">{signIn?.waiting ? t.signInWaiting : text}</p>
      <div className="mt-6 flex flex-col gap-1.5">
        {signIn && <button type="button" onClick={signIn.start} className={`button h-9 justify-center ${signIn.waiting ? "bg-side" : "primary"}`}>{signIn.waiting ? t.signInAgain : t.signIn}</button>}
        {signIn?.waiting ? <button type="button" onClick={signIn.cancel} className="button h-9 justify-center">{t.cancel}</button> : children}
      </div>
      {signIn?.error && <p role="alert" className="mt-3 text-danger">{signIn.error}</p>}
    </div>
  </main>
)

export const SignIn = ({ signIn }: { signIn?: SignInState }) => <Page title={signIn ? t.title : t.signedOut} text={signIn ? t.signInText : ""} signIn={signIn} />

export const OtherAccount = ({ count, signIn, onDiscard }: { count: number; signIn?: SignInState; onDiscard: () => void }) => (
  <Page title={t.otherAccount} text={t.otherAccountText(count)} signIn={signIn}>
    <button type="button" onClick={onDiscard} className="button h-9 justify-center text-danger">{t.discardOther}</button>
  </Page>
)

/** For the header and the settings, while the events on the device can still be used. */
export const SignInButton = ({ signIn }: { signIn: SignInState }) => (
  <>
    <button type="button" onClick={signIn.waiting ? signIn.cancel : signIn.start} className="button shrink-0 bg-side text-accent">{signIn.waiting ? t.cancel : t.signIn}</button>
    {(signIn.waiting || signIn.error) && <span role={signIn.error ? "alert" : undefined} className={`truncate ${signIn.error ? "text-danger" : "text-mute"}`}>{signIn.error ?? t.signInWaiting}</span>}
  </>
)

export function AccountSettings({ accounts, signedOut, signIn, unsent, onSignOut }: { accounts: Accounts; signedOut: boolean; signIn?: SignInState; unsent: number; onSignOut: () => Promise<void> }) {
  const [account, setAccount] = useState<Account | null>(null)
  const [busy, setBusy] = useState(false)
  useEffect(() => {
    let current = true
    void accounts.current().then((found) => current && setAccount(found), () => {})
    return () => void (current = false)
  }, [accounts, signedOut])
  const leave = () => {
    setBusy(true)
    void onSignOut().finally(() => setBusy(false))
  }
  return (
    <>
      {signedOut ? (
        <Row title={t.signedOut}>{signIn && <SignInButton signIn={signIn} />}</Row>
      ) : (
        <Row title={account?.email ? t.signedInAs : t.noEmail} text={account?.email ?? undefined}>{null}</Row>
      )}
      <Row title={t.signOut} text={t.signOutText}>
        <AlertDialog>
          <AlertDialogTrigger disabled={busy} className="button bg-side"><Icon name="quit" />{t.signOut}</AlertDialogTrigger>
          <AlertDialogBackdrop className="fixed inset-0 z-30 bg-scrim" />
          <AlertDialogContent className="popup fixed inset-0 z-40 m-auto h-fit w-88 p-5">
            <AlertDialogTitle className="text-[15px] font-semibold">{t.signOut}</AlertDialogTitle>
            <AlertDialogDescription className="mt-1 mb-4 text-mute">{t.signOutText}</AlertDialogDescription>
            {unsent > 0 && <p className="-mt-2 mb-4 text-danger">{t.signOutUnsent(unsent)}</p>}
            <div className="flex justify-end gap-1.5">
              <AlertDialogClose className="button">{t.cancel}</AlertDialogClose>
              <AlertDialogClose onClick={leave} className="button primary">{t.signOut}</AlertDialogClose>
            </div>
          </AlertDialogContent>
        </AlertDialog>
      </Row>
    </>
  )
}
