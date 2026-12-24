/** Which page this tab was loaded with (index.html's `page-build`); the state says which one is served now. */
export const loadedBuild = () => document.querySelector<HTMLMetaElement>('meta[name="page-build"]')?.content ?? "";
