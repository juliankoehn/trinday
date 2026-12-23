import { viewTz } from "../dates"
import { countries, countryName, FIRST, guessPlace, LAST, type Place, useRegions } from "../holidays"
import { t } from "../i18n"
import { placesOf, type Settings } from "../settings"
import { Choice } from "./Choice"
import { Icon } from "./icons"
import { Picker } from "./Picker"
import { Row } from "./Preferences"
import { ZonePicker } from "./ZonePicker"

const items = countries.map((code) => ({ value: code, label: countryName(code), keywords: [code] }))

function RegionChoice({ label, place, onChange }: { label: string; place: Place; onChange: (place: Place) => void }) {
  const regions = useRegions(place.country)
  if (!regions.length) return null
  return (
    <Choice
      label={label} value={place.region || "all"} items={[{ value: "all", label: t.wholeCountry }, ...regions.map(([value, label]) => ({ value, label }))]}
      onChange={(region) => onChange({ ...place, region: region === "all" ? "" : region })}
    />
  )
}

export function PlaceSettings({ settings, onChange }: { settings: Settings; onChange: (part: Partial<Settings>) => void }) {
  const place = settings.place ?? guessPlace()
  const more = settings.moreHolidays
  const replace = (place: Place) => onChange({ moreHolidays: more.map((one) => (one.country === place.country ? place : one)) })
  return (
    <>
      <Row title={t.country} text={settings.place ? t.countryText : t.countryGuessed}>
        <div className="flex w-56 flex-col gap-1.5">
          <Picker label={t.country} text={place ? countryName(place.country) : t.chooseCountry} search={t.searchCountry} value={place?.country ?? null} items={items} onChange={(country) => country !== place?.country && onChange({ place: { country, region: "" }, moreHolidays: more.filter((one) => one.country !== country) })} />
          {place && <RegionChoice key={place.country} label={t.region} place={place} onChange={(place) => onChange({ place })} />}
        </div>
      </Row>
      <Row title={t.zone} text={settings.tz ? t.zoneChosen : t.zoneSystem}>
        <div className="flex w-56 gap-1.5">
          <ZonePicker label={t.zone} value={viewTz()} onChange={(tz) => onChange({ tz })} />
          {settings.tz && <button type="button" aria-label={t.useSystemZone} title={t.useSystemZone} onClick={() => onChange({ tz: null })} className="icon-button"><Icon name="undo" /></button>}
        </div>
      </Row>
      <Row title={t.moreHolidays} text={t.moreHolidaysText}>
        <div className="flex w-56 flex-col gap-1.5">
          {more.map((one) => (
            <div key={one.country} role="group" aria-label={countryName(one.country)} className="flex flex-col gap-1.5">
              <span className="flex h-7.5 items-center rounded-[7px] bg-side pl-2">
                <span className="flex-1 truncate">{countryName(one.country)}</span>
                <button type="button" aria-label={t.removeZone(countryName(one.country))} onClick={() => onChange({ moreHolidays: more.filter((other) => other !== one) })} className="icon-button"><Icon name="close" /></button>
              </span>
              <RegionChoice label={t.region} place={one} onChange={replace} />
            </div>
          ))}
          {more.length < 10 && <Picker label={t.addCountry} search={t.searchCountry} value={null} items={items.filter(({ value }) => !placesOf(settings).some(({ country }) => country === value))} onChange={(country) => onChange({ moreHolidays: [...more, { country, region: "" }], hiddenHolidays: settings.hiddenHolidays.filter((code) => code !== country) })} />}
        </div>
      </Row>
      <p className="mt-4 border-t border-line pt-3 text-mute">{t.holidaySource(FIRST, LAST)}</p>
    </>
  )
}
