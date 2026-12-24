import "../app.css"
import { createRoot } from "react-dom/client"
import { locale } from "../i18n"
import { publicApi } from "./api"
import { Book } from "./Book"

document.documentElement.lang = locale
createRoot(document.getElementById("app")!).render(<Book api={publicApi} />)
