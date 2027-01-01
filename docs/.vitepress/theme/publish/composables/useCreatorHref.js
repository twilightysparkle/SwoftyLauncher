import { useLinks } from "../../links";

export function useCreatorHref() {
  const { to } = useLinks();
  return (id) => `${to("/addons/")}?creator=${encodeURIComponent(id)}`;
}
