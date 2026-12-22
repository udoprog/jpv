import type { DomainSettings } from '../lib/lib.ts';
import * as lib from '../lib/lib.ts';
import * as compat from '../lib/compat.ts';

const B = compat.getBrowser();

interface Elements {
    power: HTMLInputElement;
    domain: HTMLDivElement;
    status: HTMLDivElement;
    hint: HTMLDivElement;
    select: HTMLInputElement;
    unavailable: HTMLDivElement;
}

function setupToggles(elements: Elements, host: string, setting: DomainSettings) {
    let save = async () => {
        updateState(elements, setting);

        try {
            await lib.saveDomainSettings(host, setting);
        } catch (e) {
            console.error('failed to save settings', e);
        }
    };

    elements.select.addEventListener('change', async () => {
        setting.select = elements.select.checked;
        await save();
    });

    elements.power.addEventListener('click', async () => {
        setting.enabled = !setting.enabled;
        await save();
    });

    elements.power.classList.add('clickable');
    updateState(elements, setting);
}

function updateState(elements: Elements, setting: DomainSettings) {
    elements.power.classList.toggle('active', setting.enabled);
    elements.hint.classList.toggle('active', setting.enabled);
    elements.status.textContent = setting.enabled ? 'enabled' : 'disabled';
    elements.select.checked = setting.select;
    elements.select.disabled = !setting.enabled;
}

async function setup() {
    let tabs = await B.tabsQuery({ active: true, currentWindow: true });

    if (tabs.length !== 1) {
        return;
    }

    let [tab] = tabs;

    let host = lib.supportedHost(tab.url);

    if (host === null) {
        return;
    }

    let elements = {
        power: document.getElementById('power') as HTMLInputElement,
        domain: document.getElementById('domain') as HTMLDivElement,
        status: document.getElementById('status') as HTMLDivElement,
        hint: document.getElementById('hint') as HTMLDivElement,
        select: document.getElementById('select') as HTMLInputElement,
        unavailable: document.getElementById('unavailable') as HTMLDivElement,
    } as Elements;

    elements.domain.textContent = host || 'local files';
    setupToggles(elements, host, await lib.loadDomainSetting(host));

    // Last, since it can take a while and the toggles don't depend on it.
    let available = await lib.checkAvailable();
    elements.unavailable.classList.toggle('active', !available);
}

window.addEventListener('load', () => {
    setup();
});
