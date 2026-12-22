import { JSDOM } from 'jsdom';

type Data = { [key: string]: any };

/**
 * Stand in for the parts of the `chrome` API which the extension uses, with
 * `stored` as the synced storage.
 *
 * It has to be installed before anything which uses `lib/compat.ts` is loaded.
 */
export function installChrome(stored: Data = {}, tabs: Data[] = []) {
    let listeners: { [key: string]: (...args: any[]) => Promise<void> } = {};
    let event = (name: string) => ({ addListener: (cb: any) => { listeners[name] = cb; } });
    let icons: Data[] = [];

    let findTab = (id: number) => {
        let tab = tabs.find(tab => tab.id === id);

        if (tab === undefined) {
            throw new Error(`No tab with id: ${id}.`);
        }

        return tab;
    };

    let chrome = {
        storage: {
            sync: {
                get: (key: string, cb: (data: Data) => void) => cb(key in stored ? { [key]: structuredClone(stored[key]) } : {}),
                set: (data: Data, cb: () => void) => {
                    Object.assign(stored, structuredClone(data));
                    cb();
                },
            },
            onChanged: event('storageChanged'),
        },
        tabs: {
            get: async (id: number) => findTab(id),
            query: (_query: Data, cb: (tabs: Data[]) => void) => cb(tabs),
            onUpdated: event('tabUpdated'),
            onActivated: event('tabActivated'),
        },
        runtime: { onInstalled: event('installed') },
        action: {
            setIcon: async (details: Data) => {
                findTab(details.tabId);
                icons.push({ tabId: details.tabId, icon: details.path['19'] });
            },
        },
    };

    Object.assign(globalThis, { chrome });
    return { stored, tabs, listeners, icons };
}

/**
 * Install the given page as the current one, without running its scripts.
 */
export async function installPage(path: string) {
    let { window } = await JSDOM.fromFile(new URL(`../${path}`, import.meta.url).pathname);
    Object.assign(globalThis, { window, document: window.document });
    return window;
}

/**
 * Let everything which is pending finish.
 */
export function settle(): Promise<void> {
    return new Promise(resolve => setTimeout(resolve, 20));
}
