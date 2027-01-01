import { onBeforeUnmount, onMounted } from "vue";
import { session } from "../../site/account";

export function useLeaveGuard({ form, upload, acting }) {
  function holdPage(event) {
    if (!form.dirty.value && upload.phase.value !== "publishing") return;
    event.preventDefault();
    event.returnValue = "";
  }

  onMounted(() => {
    window.addEventListener("beforeunload", holdPage);
    session.leaving = () => {
      const whose = acting.isGroup.value ? "the publisher" : "your creator";
      return !form.dirty.value || window.confirm(`Sign out and lose the unsaved changes to ${whose} profile?`);
    };
  });

  onBeforeUnmount(() => {
    window.removeEventListener("beforeunload", holdPage);
    session.leaving = null;
  });
}
