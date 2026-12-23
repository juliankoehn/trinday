import { Icon } from "../parts/icons"
import type { Item } from "./item"

/** Small signs before the title. The label of the event says the same in words. */
export const Marks = ({ item }: { item: Item }) => (
  <>
    {item.done !== undefined && (
      <span data-tick="" className="mr-1 inline-grid size-3.5 cursor-pointer place-items-center rounded-full border-[1.5px] border-(--tone) align-[-2px] [&_svg]:size-2.5">{item.done && <Icon name="check" />}</span>
    )}
    {item.private && <span className="mr-0.5 inline-block align-[-2px] [&_svg]:size-3"><Icon name="lock" /></span>}
  </>
)
