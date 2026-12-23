import { AlertDialog, AlertDialogBackdrop, AlertDialogClose, AlertDialogContent, AlertDialogDescription, AlertDialogTitle } from "@ui-sdk/react/alert-dialog"
import { Avatar, AvatarFallback, AvatarImage } from "@ui-sdk/react/avatar"
import { Menu, MenuContent, MenuItem, MenuSeparator, MenuTrigger } from "@ui-sdk/react/menu"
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

export type User = Account & { picture?: string }

/** Who is signed in, or was when `signedOut`. */
export function useUser(accounts: Accounts | undefined, signedOut: boolean) {
  const [user, setUser] = useState<User>()
  useEffect(() => {
    let current = true
    if (!accounts || signedOut) return
    void (async () => {
      const account = await accounts.current().catch(() => null)
      if (!current) return
      setUser(account ?? undefined)
      const picture = account && (await accounts.picture().catch(() => null))
      if (current && picture) setUser({ ...account, picture })
    })()
    return () => void (current = false)
  }, [accounts, signedOut])
  return user
}

const initialsOf = ({ name, email }: Account) => {
  const words = (name || email || "").split(/\s+/).filter(Boolean)
  return [words[0], words.length > 1 && words.at(-1)].map((word) => (word ? [...word][0].toLocaleUpperCase() : "")).join("")
}

export const UserPicture = ({ user, className }: { user?: User; className: string }) => (
  <Avatar className={`relative grid shrink-0 place-items-center overflow-hidden rounded-full bg-hover font-semibold text-ink ${className}`}>
    {user?.picture && <AvatarImage src={user.picture} alt="" className="absolute inset-0 size-full object-cover" />}
    <AvatarFallback aria-hidden="true">{(user && initialsOf(user)) || <Icon name="user" />}</AvatarFallback>
  </Avatar>
)

type MenuProps = { user?: User; signedOut: boolean; onSettings: () => void; onSignIn?: () => void; onSignOut: () => void }

export function AccountMenu({ user, signedOut, onSettings, onSignIn, onSignOut }: MenuProps) {
  const title = signedOut ? t.signedOut : user?.name || user?.email || t.noEmail
  const text = signedOut || user?.name ? user?.email : undefined
  const item = "flex h-8 cursor-pointer items-center gap-2.5 rounded-[7px] px-2.5 outline-0 data-highlighted:bg-hover"
  return (
    <Menu onAction={(id) => void setTimeout({ settings: onSettings, signIn: onSignIn, signOut: onSignOut }[id] ?? (() => {}))}>
      <MenuTrigger aria-label={t.account(title)} title={title} className="relative mt-1 grid size-10 place-items-center rounded-full hover:bg-hover data-open:bg-hover">
        <UserPicture user={user} className="size-7.5 text-xs" />
        {signedOut && <span className="absolute right-0.5 bottom-0.5 size-2.5 rounded-full border-2 border-side bg-danger" />}
      </MenuTrigger>
      <MenuContent side="right" align="end" sideOffset={10} collisionPadding={12} aria-label={t.account(title)} className="popup z-30 w-64 p-1 outline-0">
        <div className="flex items-center gap-3 px-2.5 pt-2 pb-2.5">
          <UserPicture user={user} className="size-9" />
          <div className="min-w-0">
            <p className="truncate font-semibold">{title}</p>
            {text && <p className="truncate text-mute">{text}</p>}
          </div>
        </div>
        <MenuSeparator className="mx-2 my-1 h-px bg-line" />
        <MenuItem value="settings" className={item}><Icon name="settings" />{t.settings}</MenuItem>
        {signedOut && onSignIn && <MenuItem value="signIn" className={item}><Icon name="user" />{t.signIn}</MenuItem>}
        <MenuItem value="signOut" className={item}><Icon name="quit" />{t.signOut}</MenuItem>
      </MenuContent>
    </Menu>
  )
}

export const SignOutDialog = ({ open, unsent, onOpenChange, onSignOut }: { open: boolean; unsent: number; onOpenChange: (open: boolean) => void; onSignOut: () => void }) => (
  <AlertDialog open={open} onOpenChange={onOpenChange}>
    <AlertDialogBackdrop className="fixed inset-0 z-30 bg-scrim" />
    <AlertDialogContent className="popup fixed inset-0 z-40 m-auto h-fit w-88 p-5">
      <AlertDialogTitle className="text-[15px] font-semibold">{t.signOut}</AlertDialogTitle>
      <AlertDialogDescription className="mt-1 mb-4 text-mute">{t.signOutText}</AlertDialogDescription>
      {unsent > 0 && <p className="-mt-2 mb-4 text-danger">{t.signOutUnsent(unsent)}</p>}
      <div className="flex justify-end gap-1.5">
        <AlertDialogClose className="button">{t.cancel}</AlertDialogClose>
        <AlertDialogClose onClick={onSignOut} className="button primary">{t.signOut}</AlertDialogClose>
      </div>
    </AlertDialogContent>
  </AlertDialog>
)

export const AccountSettings = ({ user, signedOut, signIn, onSignOut }: { user?: User; signedOut: boolean; signIn?: SignInState; onSignOut: () => void }) => (
  <>
    {signedOut ? (
      <Row title={t.signedOut}>{signIn && <SignInButton signIn={signIn} />}</Row>
    ) : (
      <Row title={user?.name || (user?.email ? t.signedInAs : t.noEmail)} text={user?.email ?? undefined}><UserPicture user={user} className="size-9" /></Row>
    )}
    <Row title={t.signOut} text={t.signOutText}>
      <button type="button" onClick={onSignOut} className="button bg-side"><Icon name="quit" />{t.signOut}</button>
    </Row>
  </>
)
