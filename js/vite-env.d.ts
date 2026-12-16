/// <reference types="vite/client" />

declare module "virtual:prism-languages" {
  export const load: Record<string, string[]>;
  export const aliases: Record<string, string>;
}

declare module "virtual:emoji" {
  export const emojis: [string, string, string, string, number, string[]][];
  export const groups: { id: number; label: string }[];
}
