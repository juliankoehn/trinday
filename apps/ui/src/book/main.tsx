import "../app.css"
import { createRoot } from "react-dom/client"
import { locale } from "../i18n"
import { keepScale } from "../phone"
import { publicApi } from "./api"
import { Book } from "./Book"

document.documentElement.lang = locale
keepScale()
createRoot(document.getElementById("app")!).render(<Book api={publicApi()} />)
