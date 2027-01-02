import { createRouter, createWebHistory } from 'vue-router';
import Projects from '../projects/Projects.vue';
import ProjectView from '../projects/ProjectView.vue';
import SetupMode from '../projects/SetupMode.vue';
import WorkMode from '../projects/WorkMode.vue';
import AgentMode from '../projects/AgentMode.vue';
import IngestorView from '../ingestor/IngestorView.vue';
import AssembleMode from '../ingestor/AssembleMode.vue';
import ProcessMode from '../ingestor/ProcessMode.vue';
import FoliosView from '../folios/FoliosView.vue';
import AssistMode from '../folios/AssistMode.vue';
import CropMode from '../folios/CropMode.vue';
import HintMode from '../folios/HintMode.vue';
import EditMode from '../folios/EditMode.vue';
import BridgeMode from '../folios/BridgeMode.vue';
import Settings from '../settings/Settings.vue';
import RecogniseMode from "../folios/RecogniseMode.vue";
import CodexView from '../codex/CodexView.vue';
import CodexEditMode from '../codex/EditMode.vue';
import CodexStructureMode from '../codex/StructureMode.vue';
import CodexCompileMode from '../codex/CompileMode.vue';
import BinderyView from '../bindery/BinderyView.vue';
import BinderyExportMode from '../bindery/ExportMode.vue';

const projectProps = (route: { params: Record<string, unknown> }) => ({
    machineName: String(route.params.machineName),
    projectName: String(route.params.machineName),
});

const folioProps = (route: { params: Record<string, unknown> }) => ({
    ...projectProps(route),
    initialPageStem: route.params.page ? String(route.params.page) : undefined,
});

export const router = createRouter({
    history: createWebHistory(),
    routes: [
        {
            path: '/settings',
            name: 'settings',
            component: Settings,
        },
        {
            path: '/projects',
            name: 'projects',
            component: Projects,
        },
        {
            // The project's own index: its setup, and the work items on it.
            // Same shape as the Ingestor, Folios and Codex groups below -- a
            // shell with named children, which is what the nav bar's subpage
            // strip is built on.
            path: '/projects/:machineName',
            component: ProjectView,
            props: projectProps,
            children: [
                {
                    path: '',
                    redirect: { name: 'project-setup' },
                },
                {
                    path: 'setup',
                    name: 'project-setup',
                    component: SetupMode,
                    props: projectProps,
                },
                {
                    path: 'work',
                    name: 'project-work',
                    component: WorkMode,
                    props: projectProps,
                },
                {
                    path: 'agent',
                    name: 'project-agent',
                    component: AgentMode,
                    props: projectProps,
                },
            ],
        },
        {
            path: '/projects/:machineName/ingestor',
            component: IngestorView,
            props: projectProps,
            children: [
                {
                    path: '',
                    redirect: { name: 'ingestor-assemble' },
                },
                {
                    path: 'assemble/:page?',
                    name: 'ingestor-assemble',
                    component: AssembleMode,
                    props: folioProps,
                },
                {
                    path: 'process/:page?',
                    name: 'ingestor-process',
                    component: ProcessMode,
                    props: folioProps,
                },
            ],
        },
        {
            path: '/projects/:machineName/folios',
            component: FoliosView,
            props: projectProps,
            children: [
                {
                    path: '',
                    redirect: { name: 'folios-assist' },
                },
                {
                    path: 'assist/:page?',
                    name: 'folios-assist',
                    component: AssistMode,
                    props: folioProps,
                },
                {
                    path: 'crop/:page?',
                    name: 'folios-crop',
                    component: CropMode,
                    props: folioProps,
                },
                {
                    path: 'hint/:page?',
                    name: 'folios-hint',
                    component: HintMode,
                    props: folioProps,
                },
                {
                    path: 'recognise/:page?',
                    name: 'folios-recognise',
                    component: RecogniseMode,
                    props: folioProps,
                },
                {
                    path: 'edit/:page?',
                    name: 'folios-edit',
                    component: EditMode,
                    props: folioProps,
                },
                {
                    path: 'bridge/:page?',
                    name: 'folios-bridge',
                    component: BridgeMode,
                    props: folioProps,
                },
            ],
        },
        {
            path: '/projects/:machineName/codex',
            component: CodexView,
            props: projectProps,
            children: [
                {
                    path: '',
                    redirect: { name: 'codex-structure' },
                },
                {
                    path: 'edit/:page?',
                    name: 'codex-edit',
                    component: CodexEditMode,
                    props: folioProps,
                },
                {
                    // No :page. The structure tree spans the whole book, so
                    // there is no page for the route to carry -- which is the
                    // difference between this screen and every other one.
                    path: 'structure',
                    name: 'codex-structure',
                    component: CodexStructureMode,
                    props: projectProps,
                },
                {
                    // No :page either, and for the same reason: a section is
                    // read across however many pages carry it.
                    path: 'compile',
                    name: 'codex-compile',
                    component: CodexCompileMode,
                    props: projectProps,
                },
            ],
        },
        {
            // The Bindery. No :page in any of its routes, now or later: it
            // binds whole books.
            path: '/projects/:machineName/bindery',
            component: BinderyView,
            props: projectProps,
            children: [
                {
                    path: '',
                    redirect: { name: 'bindery-export' },
                },
                {
                    path: 'export',
                    name: 'bindery-export',
                    component: BinderyExportMode,
                    props: projectProps,
                },
            ],
        },
    ],
});
