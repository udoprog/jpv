import type { StorageChange, Tab } from '../lib/compat.ts';
import * as compat from '../lib/compat.ts';
import type { DomainSettings } from '../lib/lib.ts';
import { loadDomainSetting, supportedHost, toDomainSettings } from '../lib/lib.ts';

const B = compat.getBrowser();
const S = compat.getStorage();

function makeIcon(name: string): {[key: string]: string} {
    return {
        '19': `/icons/${name}-19.png`,
        '38': `/icons/${name}-38.png`,
        '48': `/icons/${name}-48.png`,
        '64': `/icons/${name}-64.png`,
        '128': `/icons/${name}-128.png`,
        '256': `/icons/${name}-256.png`,
    };
}

const ICON = makeIcon('jpv');
const ICON_DISABLED = makeIcon('jpv-disabled');

const DOMAIN_PREFIX = 'domain/';

B.onTabUpdated.addListener(async (_tabId, _change, tab) => {
    await updateTab(tab);
});

B.onTabActivated.addListener(async ({tabId}) => {
    let tab;

    try {
        tab = await B.tabsGet(tabId);
    } catch (e) {
        console.debug('tab is gone', tabId, e);
        return;
    }

    await updateTab(tab);
});

B.onInstalled.addListener(async () => {
    for (let tab of await activeTabs()) {
        await updateTab(tab);
    }
});

S.onStorageChanged.addListener(async (changes: {[key: string]: StorageChange}) => {
    for (let [key, { newValue }] of Object.entries(changes)) {
        if (!key.startsWith(DOMAIN_PREFIX)) {
            continue;
        }

        let host = key.slice(DOMAIN_PREFIX.length);
        let setting = toDomainSettings(newValue);

        for (let tab of await activeTabs()) {
            if (supportedHost(tab.url) === host) {
                await updateIcon(tab, setting);
            }
        }
    }
});

async function activeTabs(): Promise<Tab[]> {
    try {
        return await B.tabsQuery({ active: true });
    } catch (e) {
        console.warn('failed to list tabs', e);
        return [];
    }
}

async function updateTab(tab: Tab) {
    let host = supportedHost(tab.url);

    if (host === null) {
        return;
    }

    let setting;

    try {
        setting = await loadDomainSetting(host);
    } catch (e) {
        console.warn('failed to load settings', host, e);
        return;
    }

    await updateIcon(tab, setting);
}

async function updateIcon(tab: Tab, setting: DomainSettings) {
    try {
        await B.setIcon({ tabId: tab.id, path: setting.enabled ? ICON : ICON_DISABLED });
    } catch (e) {
        // The tab might have been closed in the meantime.
        console.debug('failed to set icon', tab.id, e);
    }
}
