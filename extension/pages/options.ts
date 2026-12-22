import type { NumberSetting, Settings } from '../lib/lib.ts';
import * as lib from '../lib/lib.ts';

const NUMBERS: NumberSetting[] = ['port', 'width', 'height', 'margin'];

let defaultSettings = lib.toSettings();

interface Elements {
    debug: HTMLInputElement;
    port: HTMLInputElement;
    width: HTMLInputElement;
    height: HTMLInputElement;
    margin: HTMLInputElement;
    reset: HTMLButtonElement;
}

function setupInputs(elements: Elements, settings: Settings) {
    let save = async () => {
        updateFromSettings(elements, settings);

        try {
            await lib.saveSettings(settings);
        } catch (e) {
            console.error('failed to save settings', e);
        }
    };

    elements.debug.addEventListener('change', async () => {
        settings.debug = elements.debug.checked;
        await save();
    });

    for (let key of NUMBERS) {
        let { min, max } = lib.NUMBER_BOUNDS[key];
        elements[key].min = min.toString();
        elements[key].max = max.toString();

        elements[key].addEventListener('change', async () => {
            let value = lib.parseNumberSetting(key, elements[key].value);

            if (value === null) {
                updateFromSettings(elements, settings);
                return;
            }

            settings[key] = value;
            await save();
        });
    }

    elements.reset.addEventListener('click', async () => {
        Object.assign(settings, defaultSettings);
        await save();
    });
}

function updateFromSettings(elements: Elements, settings: Settings) {
    elements.debug.disabled = false;
    elements.debug.checked = settings.debug;

    for (let key of NUMBERS) {
        elements[key].disabled = false;
        elements[key].value = settings[key].toString();
    }

    elements.reset.disabled = lib.settingsEqual(settings, defaultSettings);
}

async function setup() {
    let elements = {
        debug: document.getElementById('debug') as HTMLInputElement,
        port: document.getElementById('port') as HTMLInputElement,
        width: document.getElementById('width') as HTMLInputElement,
        height: document.getElementById('height') as HTMLInputElement,
        margin: document.getElementById('margin') as HTMLInputElement,
        reset: document.getElementById('reset') as HTMLButtonElement,
    } as Elements;

    let settings = await lib.loadSettings();
    updateFromSettings(elements, settings);
    setupInputs(elements, settings);
}

setup();
