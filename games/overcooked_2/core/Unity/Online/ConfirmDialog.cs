using System;
using System.Reflection;
using HarmonyLib;
using UnityEngine;

namespace Swofty.Overcooked2.Core
{
    internal static class ConfirmDialog
    {
        internal static bool TryShow(string title, string body, string confirm, Action onConfirm, Action onCancel)
        {
            Type managerType = AccessTools.TypeByName("T17DialogBoxManager");
            Type dialogType = AccessTools.TypeByName("T17DialogBox");
            if (managerType == null || dialogType == null)
            {
                return false;
            }
            FieldInfo instance = AccessTools.Field(managerType, "Instance");
            if (instance != null && instance.GetValue(null) == null)
            {
                return false;
            }
            MethodInfo getDialog = AccessTools.Method(managerType, "GetDialog", new[] { typeof(bool) });
            object dialog = getDialog == null ? null : getDialog.Invoke(null, new object[] { false });
            if (dialog == null)
            {
                return false;
            }
            string legend = Legend.Current();
            Type symbols = AccessTools.Inner(dialogType, "Symbols");
            object warning = Enum.Parse(symbols, "Warning");
            AccessTools.Method(dialogType, "Initialize").Invoke(dialog, new object[] { title, body, "Text.Button.Confirm", "Text.Button.Cancel", string.Empty, warning, false, false, false });
            Component confirmButton = Ui.Field(dialog, "m_ConfirmButton") as Component;
            if (confirmButton != null)
            {
                Component text = confirmButton.GetComponentInChildren(Ui.T17Text, true);
                if (text != null)
                {
                    AccessTools.Method(Ui.T17Text, "SetNonLocalizedText").Invoke(text, new object[] { confirm });
                }
            }
            Answer answer = new Answer(legend, onConfirm, onCancel);
            FieldInfo onConfirmField = AccessTools.Field(dialogType, "OnConfirm");
            FieldInfo onDeclineField = AccessTools.Field(dialogType, "OnDecline");
            FieldInfo onCancelField = AccessTools.Field(dialogType, "OnCancel");
            onConfirmField.SetValue(dialog, Delegate.CreateDelegate(onConfirmField.FieldType, answer, "Confirm"));
            onDeclineField.SetValue(dialog, Delegate.CreateDelegate(onDeclineField.FieldType, answer, "Cancel"));
            onCancelField.SetValue(dialog, Delegate.CreateDelegate(onCancelField.FieldType, answer, "Cancel"));
            AccessTools.Method(dialogType, "Show").Invoke(dialog, null);
            return true;
        }

        internal sealed class Answer
        {
            private readonly string legend;
            private readonly Action onConfirm;
            private readonly Action onCancel;
            private bool done;

            internal Answer(string legend, Action onConfirm, Action onCancel)
            {
                this.legend = legend;
                this.onConfirm = onConfirm;
                this.onCancel = onCancel;
            }

            public void Confirm()
            {
                Finish(onConfirm);
            }

            public void Cancel()
            {
                Finish(onCancel);
            }

            private void Finish(Action action)
            {
                if (done)
                {
                    return;
                }
                done = true;
                if (legend != null)
                {
                    new Legend(legend).Restore();
                }
                Events.Invoke(action, "the confirm dialog");
            }
        }
    }
}
