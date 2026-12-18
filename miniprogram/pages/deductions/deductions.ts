// 专项附加扣除：增删条目。每次改动先确认算得出结果再保存。
import { errorMessage, requireProfile, saveChecked } from "../../lib/session";
import { formatMoney, parseMoneyInput } from "../../shared/format";
import { specialDeductionLabels as labels } from "../../shared/labels";
import type { DeductionShare, SpecialDeductionEntry, SpecialDeductionKind, UserProfile } from "../../shared/types";

type Choice = "childEducation" | "infantCare" | "elderlySupportOnlyChild" | "elderlySupportShared"
  | "continuingEducationDegree" | "continuingEducationCertificate" | "housingLoanInterest" | "housingRent";
const CHOICES: Choice[] = [
  "housingRent", "housingLoanInterest", "childEducation", "infantCare", "elderlySupportOnlyChild",
  "elderlySupportShared", "continuingEducationDegree", "continuingEducationCertificate",
];
const MONTHS = Array.from({ length: 12 }, (_, index) => `${index + 1} 月`);
const CHILDREN = Array.from({ length: 6 }, (_, index) => `${index + 1} 人`);
const SHARES: { key: DeductionShare; label: string }[] = [{ key: "full", label: "本人 100%" }, { key: "half", label: "本人 50%" }];

function describe(entry: SpecialDeductionEntry): string {
  const kind = entry.kind;
  let detail = "";
  if ("childEducation" in kind || "infantCare" in kind) {
    const item = "childEducation" in kind ? kind.childEducation : kind.infantCare;
    detail = ` · ${item.children} 人 · 本人承担 ${item.share === "full" ? "100%" : "50%"}`;
  } else if ("housingLoanInterest" in kind) {
    detail = ` · 本人承担 ${kind.housingLoanInterest.share === "full" ? "100%" : "50%"}`;
  } else if ("elderlySupportShared" in kind) {
    detail = ` · 每月 ¥ ${formatMoney(kind.elderlySupportShared.amount)}`;
  }
  const months = "continuingEducationCertificate" in kind ? `${entry.fromMonth} 月一次` : `${entry.fromMonth}–${entry.toMonth} 月`;
  return `${labels[Object.keys(kind)[0]]} · ${months}${detail}`;
}

Page({
  data: {
    ready: false,
    blurred: false,
    problem: "",
    busy: false,
    entries: [] as string[],
    adding: false,
    choices: CHOICES.map((key) => labels[key]),
    choiceIndex: 0,
    choice: CHOICES[0] as Choice,
    months: MONTHS,
    fromIndex: 0,
    toIndex: 11,
    children: CHILDREN,
    childrenIndex: 0,
    shares: SHARES,
    share: "full" as DeductionShare,
    amountText: "",
  },

  profile: null as UserProfile | null,

  onShow() {
    try {
      const loaded = requireProfile();
      if (!loaded) return;
      if (loaded.settings.blurred) {
        this.profile = null;
        this.setData({ ready: true, blurred: true, problem: "" });
        return;
      }
      this.show(loaded.profile);
      this.setData({ ready: true, blurred: false, problem: "", adding: false });
    } catch (error) {
      this.profile = null;
      this.setData({ ready: false, blurred: false, problem: errorMessage(error) });
    }
  },

  show(profile: UserProfile) {
    this.profile = profile;
    this.setData({ entries: profile.specialDeductions.map(describe) });
  },

  async save(entries: SpecialDeductionEntry[]): Promise<boolean> {
    const profile = this.profile;
    if (!profile || this.data.busy) return false;
    const updated: UserProfile = { ...profile, specialDeductions: entries };
    this.setData({ busy: true, problem: "" });
    try {
      await saveChecked(updated);
      this.show(updated);
      this.setData({ busy: false });
      return true;
    } catch (error) {
      this.setData({ busy: false, problem: `没有保存：${errorMessage(error)}` });
      return false;
    }
  },

  onBegin() { this.setData({ adding: true, problem: "" }); },
  onCancel() { this.setData({ adding: false, problem: "" }); },
  onChoice(event: WechatMiniprogram.PickerChange) {
    const choiceIndex = Number(event.detail.value);
    this.setData({ choiceIndex, choice: CHOICES[choiceIndex], problem: "" });
  },
  onPick(event: WechatMiniprogram.PickerChange) {
    this.setData({ [event.currentTarget.dataset.field as string]: Number(event.detail.value), problem: "" });
  },
  onShare(event: WechatMiniprogram.TouchEvent) { this.setData({ share: event.currentTarget.dataset.key as DeductionShare }); },
  onAmount(event: WechatMiniprogram.Input) { this.setData({ amountText: event.detail.value, problem: "" }); },

  async onAdd() {
    if (!this.profile) return;
    const { choice, fromIndex, toIndex, childrenIndex, share, amountText } = this.data;
    const once = choice === "continuingEducationCertificate";
    if (!once && toIndex < fromIndex) return this.setData({ problem: "结束月份不能早于开始月份。" });
    let kind: SpecialDeductionKind;
    switch (choice) {
      case "childEducation": kind = { childEducation: { children: childrenIndex + 1, share } }; break;
      case "infantCare": kind = { infantCare: { children: childrenIndex + 1, share } }; break;
      case "housingLoanInterest": kind = { housingLoanInterest: { share } }; break;
      case "elderlySupportShared": {
        const amount = parseMoneyInput(amountText);
        if (!amount) return this.setData({ problem: "分摊额请填正数，最多两位小数。" });
        kind = { elderlySupportShared: { amount } };
        break;
      }
      case "elderlySupportOnlyChild": kind = { elderlySupportOnlyChild: {} }; break;
      case "continuingEducationDegree": kind = { continuingEducationDegree: {} }; break;
      case "continuingEducationCertificate": kind = { continuingEducationCertificate: {} }; break;
      case "housingRent": kind = { housingRent: {} }; break;
    }
    const entry: SpecialDeductionEntry = { kind, fromMonth: fromIndex + 1, toMonth: once ? fromIndex + 1 : toIndex + 1 };
    if (await this.save([...this.profile.specialDeductions, entry])) this.setData({ adding: false, amountText: "" });
  },

  onRemove(event: WechatMiniprogram.TouchEvent) {
    const index = event.currentTarget.dataset.index as number;
    wx.showModal({
      title: "删除这项扣除",
      content: this.data.entries[index],
      confirmText: "删除",
      confirmColor: "#b42328",
      success: (result) => {
        if (result.confirm && this.profile) {
          void this.save(this.profile.specialDeductions.filter((_, position) => position !== index));
        }
      },
    });
  },
});
