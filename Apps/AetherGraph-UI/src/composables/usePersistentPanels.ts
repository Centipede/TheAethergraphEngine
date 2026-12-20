import { reactive, watch } from 'vue';
import { PANEL_IDS } from '../types/panels';
import type { PanelVisibility } from '../types';

/**
 * Returns a reactive PanelVisibility that is loaded from localStorage on first
 * call and saved back whenever any panel is toggled. Unknown keys in storage are
 * ignored; keys present in defaults but absent in storage keep their default value.
 *
 * `defaults` names only the panels this screen has an opinion about. Every other
 * panel starts shut, so adding a panel for one workspace does not oblige the
 * other nine to declare it -- and the map handed to `WorkspaceShell` is still
 * total, so looking a panel up never needs a guard.
 */
export function usePersistentPanels(key: string, defaults: Partial<PanelVisibility>): PanelVisibility {
    const allShut = Object.fromEntries(PANEL_IDS.map(id => [id, false])) as PanelVisibility;

    let initial: PanelVisibility = { ...allShut, ...defaults };
    try {
        const stored = localStorage.getItem(key);
        if (stored) {
            initial = { ...initial, ...JSON.parse(stored) };
        }
    } catch {
        // Malformed storage entry — fall back to defaults silently.
    }

    const panels = reactive<PanelVisibility>(initial);

    watch(panels, (value) => {
        localStorage.setItem(key, JSON.stringify(value));
    }, { deep: true });

    return panels;
}
