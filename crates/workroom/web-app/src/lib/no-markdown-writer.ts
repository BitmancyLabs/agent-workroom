// The page reads Markdown (react-markdown with remark-gfm) and never writes it. remark-gfm brings GitHub's Markdown
// both ways, and its writing half pulls in mdast-util-to-markdown and markdown-table: about 20 KB the page never runs.
// vite.config.ts points those two names here; what the writing half imports from them stands in, and says so if it
// is ever called.
const never = (): never => {
  throw new Error("the page does not write Markdown");
};
export const defaultHandlers = new Proxy({}, { get: () => never });
export const toMarkdown = never;
export const markdownTable = never;
