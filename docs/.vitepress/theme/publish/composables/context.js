import { inject, provide } from "vue";

const KEY = Symbol("publish");

export const providePublish = (context) => provide(KEY, context);
export const usePublish = () => inject(KEY);
