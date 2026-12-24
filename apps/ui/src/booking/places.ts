import type { SignName } from "../parts/brands"
import type { PlaceKind } from "./api"

export const PLACE_SIGNS: Record<PlaceKind, SignName> = { address: "pin", online: "video", meet: "googleMeet", teams: "teams", phone: "phone", guest: "pin" }
