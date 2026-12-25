import type { ReactNode } from "react"
import { Icon } from "../parts/icons"
import type { Team, TeamSetup } from "./team"
import { w } from "./words"

const initials = (name: string) => name.trim().split(/\s+/).slice(0, 2).map((word) => [...word][0]).join("").toUpperCase()

/** People are round, teams are square. */
const Mark = ({ team, small }: { team?: string; small?: boolean }) => (
  <span aria-hidden="true" className={`grid shrink-0 place-items-center font-semibold ${small ? "size-5 text-[9px]" : "size-6 text-[10px]"} ${team === undefined ? "rounded-full bg-hover" : "rounded-[6px] bg-ink text-paper"}`}>
    {team === undefined ? <Icon name="user" /> : initials(team)}
  </span>
)

const SPACE = "flex h-9 w-full items-center gap-2.5 rounded-[9px] border border-transparent px-1.5 text-left hover:bg-hover phone:h-10 phone:w-auto phone:max-w-52 phone:shrink-0 phone:pr-3"

/** Who the pages below are about: the user alone, or one of the teams. */
export function Spaces({ active, teams, onPick }: { /** The id of a team, or "new". */ active?: string; /** Unknown until they have arrived. */ teams?: Pick<Team, "id" | "name">[]; onPick: (team?: string) => void }) {
  const space = (id: string | undefined, name: string, mark: ReactNode) => (
    <li key={id ?? "own"} className="phone:shrink-0">
      <button type="button" aria-current={active === id ? "true" : undefined} onClick={() => active !== id && onPick(id)} className={`${SPACE} aria-[current=true]:border-line aria-[current=true]:bg-paper aria-[current=true]:font-semibold`}>
        {mark}<span className="min-w-0 flex-1 truncate">{name}</span>
      </button>
    </li>
  )
  return (
    <div role="group" aria-label={w.team.which} className="mb-3 flex flex-col gap-0.5 border-b border-line pb-3 phone:mb-0 phone:flex-row phone:gap-1.5 phone:overflow-x-auto phone:border-b-0 phone:pb-0 phone:[scrollbar-width:none]">
      <ul className="phone:contents">{space(undefined, w.team.personal, <Mark />)}</ul>
      <h2 className="mt-2.5 mb-0.5 px-1.5 text-xs font-medium text-mute phone:sr-only">{w.team.teams}</h2>
      {!!teams?.length && <ul className="flex flex-col gap-0.5 phone:contents">{teams.map(({ id, name }) => space(id, name, <Mark team={name} />))}</ul>}
      {teams?.length === 0 && active !== "new" && <p className="mb-1.5 px-1.5 leading-snug text-mute phone:hidden">{w.team.pitch}</p>}
      <button type="button" aria-current={active === "new" ? "true" : undefined} onClick={() => active !== "new" && onPick("new")} className={teams?.length === 0 && active !== "new" ? "button mx-1.5 self-start border border-edge bg-paper phone:mx-0 phone:shrink-0" : `${SPACE} text-mute hover:text-ink aria-[current=true]:border-line aria-[current=true]:bg-paper aria-[current=true]:font-semibold aria-[current=true]:text-ink`}>
        {teams?.length === 0 && active !== "new" ? <Icon name="plus" /> : <span className="grid size-6 shrink-0 place-items-center"><Icon name="plus" /></span>}{w.team.create}
      </button>
    </div>
  )
}

/** Says above a page whose it is. */
export function Whose({ team, onInvite }: { team?: TeamSetup; onInvite?: () => void }) {
  const others = team?.people.filter(({ you }) => !you).map(({ name }) => name) ?? []
  return (
    <div className="mb-5 flex min-h-10 items-center gap-2.5 border-b border-line pb-3">
      <Mark team={team?.team.name} />
      <p className="min-w-0 flex-1 truncate">
        <span className="font-semibold">{team ? team.team.name : w.team.personal}</span>
        <span className="ml-2 text-mute">{!team ? w.team.onlyYou : others.length ? w.team.together(others.join(", ")) : w.team.alone}</span>
      </p>
      {team && !others.length && onInvite && <button type="button" onClick={onInvite} className="button bg-side"><Icon name="people" />{w.team.inviteFirst}</button>}
    </div>
  )
}

export const TeamName = ({ name }: { name: string }) => <p className="flex items-center gap-1.5 text-xs text-mute"><Mark team={name} small /><span className="truncate">{name}</span></p>
