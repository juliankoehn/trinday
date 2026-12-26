import "./app.css"
import { createRoot } from "react-dom/client"
import { App } from "./App"
import { api } from "./api"
import { prepareBookings } from "./booking/Area"
import { keepInvitation } from "./booking/team"
import { loadCore } from "./core"
import { browserDisk } from "./disk"
import { locale, t } from "./i18n"
import { keepScale } from "./phone"
import { desktop, returned, returnedFromPaying, returnedGrant, website } from "./shell"

document.documentElement.lang = locale
document.title = t.app
keepScale()
await loadCore()
returnedGrant()
returnedFromPaying()
keepInvitation()
createRoot(document.getElementById("app")!).render(<App api={api} disk={browserDisk()} shell={desktop() ?? (import.meta.env.DEV ? undefined : website())} notice={returned()} />)
prepareBookings()
// Shows a page of ours instead of an error of the browser while the server restarts.
if (!desktop() && !import.meta.env.DEV) void navigator.serviceWorker?.register("/away.js").catch(() => {})
