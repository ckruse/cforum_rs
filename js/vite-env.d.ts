/// <reference types="vite/client" />

declare module "virtual:prism-languages" {
  export const load: Record<string, string[]>;
  export const aliases: Record<string, string>;
}

declare module "virtual:emoji" {
  const data: [string, string, string, string][];
  export default data;
}
