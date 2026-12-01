using UnityEngine;

namespace Swofty.Overcooked2.Core
{
    internal sealed class ContentChopLook : MonoBehaviour
    {
        public Renderer Whole;
        public Renderer Cut;

        private Component client;
        private Component workable;
        private Vector3 wholeScale;
        private Vector3 cutScale;
        private int last;
        private float pulse;

        private void Start()
        {
            client = GetComponent(R.T("ClientWorkableItem"));
            workable = GetComponent(R.T("WorkableItem"));
            wholeScale = Whole.transform.localScale;
            cutScale = Cut.transform.localScale;
            Cut.enabled = false;
        }

        private void LateUpdate()
        {
            if (client == null || workable == null)
            {
                return;
            }
            int progress = (int)R.Get(client, "m_progress");
            int sub = (int)R.Get(client, "m_subProgress");
            int stages = Mathf.Max(2, (int)R.Get(workable, "m_stages"));
            int ticks = progress * 1000 + sub;
            if (ticks > last)
            {
                pulse = 1f;
            }
            last = ticks;
            bool cut = progress * 2 >= stages - 1;
            Whole.enabled = !cut;
            Cut.enabled = cut;
            pulse = Mathf.Max(0f, pulse - Time.deltaTime * 8f);
            float shrink = 1f - 0.15f * Mathf.Clamp01(progress / (float)(stages - 1));
            Vector3 squash = new Vector3(1f + 0.15f * pulse, 1f - 0.3f * pulse, 1f + 0.15f * pulse);
            Whole.transform.localScale = Vector3.Scale(wholeScale * shrink, squash);
            Cut.transform.localScale = Vector3.Scale(cutScale, squash);
        }
    }
}
