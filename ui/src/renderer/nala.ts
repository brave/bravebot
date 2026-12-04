/**
 * One place the renderer reaches Leo (Nala) React wrappers from.
 *
 * Call sites import components here rather than deep paths into `@brave/nala`.
 * The token stylesheet and icon base path are set from `nala-setup.ts` so Node
 * tests that load React components through esbuild do not have to emit CSS.
 *
 * Button, Input, Navigation, NavigationItem, TextArea and Toggle are wrapped by `withShadowAttrs`
 * (see `nala-a11y.tsx`): Leo's React wrappers drop `aria-*` props, so an icon-only button would
 * have no accessible name. ButtonMenu is wrapped so its anchor is not a second button around the
 * Button inside it. Everything else is Leo's own export.
 *
 * Fonts stay system: Leo's `--leo-font-*` tokens already name `system-ui` / SF /
 * Segoe, and this app does not load Inter or Poppins.
 */

import LeoButton from '@brave/nala/react/button'
import LeoButtonMenu from '@brave/nala/react/buttonMenu'
import LeoInput from '@brave/nala/react/input'
import LeoNavigation from '@brave/nala/react/navigation'
import LeoNavigationItem from '@brave/nala/react/navigationItem'
import LeoTextArea from '@brave/nala/react/textarea'
import LeoToggle from '@brave/nala/react/toggle'
import { withPlainMenuAnchor, withShadowAttrs } from './nala-a11y'

export const Button = withShadowAttrs(LeoButton, 'button, a')
export const ButtonMenu = withPlainMenuAnchor(LeoButtonMenu)
export const Input = withShadowAttrs(LeoInput, 'input', { flattenTabindex: true })
export const Navigation = withShadowAttrs(LeoNavigation, 'nav')
export const NavigationItem = withShadowAttrs(LeoNavigationItem, 'button, a')
export const TextArea = withShadowAttrs(LeoTextArea, 'textarea', { flattenTabindex: true })
export const Toggle = withShadowAttrs(LeoToggle, 'button')

export { default as Alert } from '@brave/nala/react/alert'
export { default as Checkbox } from '@brave/nala/react/checkbox'
export { default as Collapse } from '@brave/nala/react/collapse'
export { default as Dialog } from '@brave/nala/react/dialog'
export { default as Dropdown } from '@brave/nala/react/dropdown'
export { default as FormItem } from '@brave/nala/react/formItem'
export { default as Hr } from '@brave/nala/react/hr'
export { default as Icon } from '@brave/nala/react/icon'
export { default as Label } from '@brave/nala/react/label'
export { default as Link } from '@brave/nala/react/link'
export { default as Menu } from '@brave/nala/react/menu'
export { default as ProgressBar } from '@brave/nala/react/progressBar'
export { default as ProgressRing } from '@brave/nala/react/progressRing'
export { default as SegmentedControl } from '@brave/nala/react/segmentedControl'
export { default as ControlItem } from '@brave/nala/react/segmentedControlItem'
export { default as Tabs } from '@brave/nala/react/tabs'
export { default as TabItem } from '@brave/nala/react/tabItem'
export { default as Tooltip } from '@brave/nala/react/tooltip'
export type { IconName } from '@brave/nala/icons/meta'
export { setIconBasePath } from '@brave/nala/react/icon'
