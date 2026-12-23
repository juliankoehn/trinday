import type { Connection, Mirror } from "./api"
import type { Data, Step } from "./store"

export type Saved = Data & { workspace: string; account?: string; connections?: Connection[]; mirrors?: Mirror[]; queue: Step[] }
export type Disk = {
  load(): Promise<Saved | undefined>
  save(saved: Saved): Promise<void>
  /** Removes everything, at the latest before the next load. */
  clear(): Promise<void>
}

const finished = (transaction: IDBTransaction) =>
  new Promise<void>((resolve, reject) => {
    transaction.oncomplete = () => resolve()
    transaction.onabort = () => reject(transaction.error)
  })
const done = <T>(request: IDBRequest<T>) =>
  new Promise<T>((resolve, reject) => {
    request.onsuccess = () => resolve(request.result)
    request.onerror = () => reject(request.error)
  })

async function open() {
  const request = indexedDB.open("calendar", 1)
  request.onupgradeneeded = () => request.result.createObjectStore("state")
  return done(request)
}

/** Only one window may own the disk, or two queues would overwrite each other. */
function claim() {
  if (!navigator.locks) return Promise.resolve(true)
  return new Promise<boolean>((resolve) => {
    void navigator.locks.request("calendar-disk", { ifAvailable: true }, (lock) => {
      resolve(lock !== null)
      return lock ? new Promise(() => {}) : undefined
    })
  })
}

/** Set while everything has to go, so a crash in between does not bring it back. */
const WIPE = "wipe"

export function browserDisk(): Disk {
  let database: Promise<IDBDatabase | undefined> | undefined
  const ready = () => (database ??= claim().then((mine) => (mine ? open() : undefined)))
  let written: Partial<Saved> = {}
  return {
    async load() {
      if (localStorage.getItem(WIPE)) return void (await this.clear())
      const store = (await ready())?.transaction("state").objectStore("state")
      if (!store) return
      const [server, queue] = await Promise.all([done(store.get("server")), done(store.get("queue"))])
      return server && { ...server, queue: queue ?? [] }
    },
    async save(saved) {
      const db = await ready()
      if (!db) throw new Error("another window owns the disk")
      const { workspace, account, connections, mirrors, calendars, events, queue } = saved
      const transaction = db.transaction("state", "readwrite", { durability: "strict" })
      const store = transaction.objectStore("state")
      if (written.calendars !== calendars || written.events !== events || written.account !== account || written.connections !== connections || written.mirrors !== mirrors) store.put({ workspace, account, connections, mirrors, calendars, events }, "server")
      store.put(queue, "queue")
      await finished(transaction)
      written = saved
      localStorage.removeItem(WIPE)
    },
    async clear() {
      localStorage.setItem(WIPE, "1")
      written = {}
      const transaction = (await ready())?.transaction("state", "readwrite", { durability: "strict" })
      if (!transaction) return
      transaction.objectStore("state").clear()
      await finished(transaction)
      localStorage.removeItem(WIPE)
    },
  }
}
