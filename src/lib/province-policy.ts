import type { CustomCityKind } from "./types";

export interface ProvinceBaseReference {
  year: number;
  kinds: CustomCityKind[];
  baseMin: string;
  baseMax: string;
  effectiveFrom?: string;
  effectiveTo?: string;
  url: string;
  title: string;
}

export const provinceBaseReferences: Record<string, ProvinceBaseReference[]> = {
  天津: [
    { year: 2026, kinds: ["pension", "medical", "unemployment", "injury", "maternity"], baseMin: "5124", baseMax: "25620",
      effectiveFrom: "2026-01-01", effectiveTo: "2026-08-31",
      url: "https://tianjin.chinatax.gov.cn/11200000000/0300/030005/20260122110612385.shtml",
      title: "天津 2026 年 1–8 月职工社保缴费基数" },
    { year: 2026, kinds: ["pension", "medical", "unemployment", "injury", "maternity"], baseMin: "5180", baseMax: "25902",
      effectiveFrom: "2026-09-01", effectiveTo: "2026-12-31",
      url: "https://tianjin.chinatax.gov.cn/11200000000/0300/030004/03000419/20260824171546537.shtml",
      title: "天津 2026 年 9 月起职工社保缴费基数" },
  ],
  重庆: [{
    year: 2026, kinds: ["pension", "medical", "unemployment", "injury", "maternity"], baseMin: "4553", baseMax: "22765",
    url: "https://chinajob.mohrss.gov.cn/c/2026-11-16/642272.shtml",
    title: "重庆 2026 年职工社保个人缴费基数（需核对具体适用期）",
  }],
  山东: [{
    year: 2026, kinds: ["pension", "medical", "unemployment", "injury"], baseMin: "4573", baseMax: "22863",
    url: "https://www.jinan.gov.cn/col/col118356/art/2026/art_9d5e63220137445a87d95453ab6b51b9.html",
    title: "山东 2026 年职工社保个人缴费基数（需核对具体适用期）",
  }],
  云南: [
    { year: 2026, kinds: ["pension", "unemployment", "injury"], baseMin: "4403", baseMax: "22017",
      url: "https://hrss.yn.gov.cn/NewsView.aspx?ClassID=552&NewsID=65761",
      title: "云南 2026 年养老、失业、工伤个人缴费基数（需核对具体适用期）" },
    { year: 2026, kinds: ["medical", "maternity"], baseMin: "4403", baseMax: "22017",
      effectiveFrom: "2026-09-01", effectiveTo: "2026-12-31",
      url: "https://hrss.yn.gov.cn/NewsView.aspx?ClassID=552&NewsID=65761",
      title: "云南 2026 年 9 月起职工医保及生育个人缴费基数" },
  ],
  四川: [{
    year: 2026,
    kinds: ["pension", "unemployment", "injury"],
    baseMin: "4699",
    baseMax: "23493",
    url: "https://rst.sc.gov.cn/rst/gsgg/2026/9/7/8b8edb37d4cd43ed995a0055f46b7705.shtml",
    title: "四川省 2026 年度养老、失业、工伤缴费基数上下限",
  }],
  广东: [{
    year: 2026, kinds: ["pension"], baseMin: "5521", baseMax: "27603",
    effectiveFrom: "2026-07-01", effectiveTo: "2026-12-31",
    url: "https://guangdong.chinatax.gov.cn/gdsw/ssfggds/2026-10/08/content_b40dcb7bf605411fbb12e0f81281dc6b.shtml",
    title: "广东省企业职工 2026 年 7 月起养老缴费基数上下限",
  }],
  江苏: [{
    year: 2026, kinds: ["pension", "medical", "unemployment", "injury", "maternity"], baseMin: "5025", baseMax: "25127",
    effectiveFrom: "2026-01-01", effectiveTo: "2026-12-31",
    url: "https://www.nanjing.gov.cn/hdjl/hygq/202610/t20261010_5923162.html",
    title: "江苏省 2026 年度五险缴费基数上下限（南京市政府说明）",
  }],
  河南: [{
    year: 2026, kinds: ["pension", "medical", "unemployment", "injury", "maternity"], baseMin: "3912", baseMax: "19560",
    effectiveFrom: "2026-07-01", effectiveTo: "2026-12-31",
    url: "https://hrss.henan.gov.cn/2026/10-10/3435886.html",
    title: "河南省 2026 年 7 月起五险个人缴费基数上下限",
  }],
  江西: [{
    year: 2026, kinds: ["pension", "unemployment", "injury"], baseMin: "3990", baseMax: "19947",
    url: "https://rst.jiangxi.gov.cn/jxsrlzyhshbzt/col/col47810/content/content_2108841302217523200.html",
    title: "江西省 2026 年度养老、失业、工伤缴费基数上下限",
  }],
  湖南: [{
    year: 2026, kinds: ["pension", "unemployment", "injury"], baseMin: "4106", baseMax: "20529",
    effectiveFrom: "2026-01-01", effectiveTo: "2026-12-31",
    url: "https://rst.hunan.gov.cn/rst/xxgk/zcfg/zxzc/202608/t20260822_34049202.html",
    title: "湖南省 2026 年度养老、失业、工伤缴费基数上下限",
  }],
  陕西: [{
    year: 2026, kinds: ["pension", "unemployment", "injury"], baseMin: "4737", baseMax: "23685",
    url: "https://rst.shaanxi.gov.cn/sy/tzgg/202608/t20260831_3672572.html",
    title: "陕西省 2026 年度养老、失业、工伤个人缴费基数上下限",
  }],
  安徽: [{
    year: 2026, kinds: ["pension", "medical", "unemployment", "injury", "maternity"], baseMin: "4354", baseMax: "21772",
    effectiveFrom: "2026-01-01", effectiveTo: "2026-12-31",
    url: "https://rsj.huaibei.gov.cn/gzdt/gfxwj/58052711.html",
    title: "安徽省 2026 年度社保个人缴费基数上下限（淮北市人社局转发）",
  }],
  山西: [{
    year: 2026, kinds: ["pension", "medical", "unemployment", "injury", "maternity"], baseMin: "4244", baseMax: "21219",
    effectiveFrom: "2026-01-01", effectiveTo: "2026-12-31",
    url: "https://shanxi.chinatax.gov.cn/web/detail/sx-11400-522-1824057",
    title: "山西省 2026 年度社保个人缴费基数上下限",
  }],
  宁夏: [{
    year: 2026, kinds: ["pension", "medical", "unemployment", "injury", "maternity"], baseMin: "5023", baseMax: "25113",
    url: "https://hrss.nx.gov.cn/xxgk/zcj/zcfg/shbz/202608/t20260828_5325572.html",
    title: "宁夏 2026 年度城镇职工社保缴费基数上下限",
  }],
  辽宁: [{
    year: 2026, kinds: ["pension"], baseMin: "4533", baseMax: "22665",
    url: "https://rst.ln.gov.cn/rst/zfxx/fdzdgknr/lzyj/rstgfxwj/lrs/2026083110175583355/index.shtml",
    title: "辽宁省 2026 年度养老个人缴费基数上下限",
  }],
  内蒙古: [{
    year: 2026, kinds: ["pension", "unemployment", "injury"], baseMin: "5058", baseMax: "25290",
    url: "https://rsj.xlgl.gov.cn/rsj/xwdt9/ttxw/2026090308400372441/index.shtml",
    title: "内蒙古 2026 年度养老、失业、工伤缴费基数上下限（锡林郭勒盟转载）",
  }],
  甘肃: [{
    year: 2026, kinds: ["pension", "unemployment", "injury"], baseMin: "4526", baseMax: "22626",
    effectiveFrom: "2026-01-01", effectiveTo: "2026-12-31",
    url: "https://rsj.pingliang.gov.cn/xwdt/tzgg/art/2026/art_df6089be6bb44d6f874207030e1036ac.html",
    title: "甘肃省 2026 年度养老、失业、工伤个人缴费基数上下限（平凉市转载）",
  }],
  新疆: [{
    year: 2026, kinds: ["pension"], baseMin: "5246", baseMax: "26231",
    url: "https://rst.xinjiang.gov.cn/xjrst/c112734/202609/234e01d8b8b9404ca3c98c2cee384903.shtml",
    title: "新疆 2026 年度养老个人缴费基数上下限",
  }],
  湖北: [{
    year: 2026, kinds: ["pension", "medical", "unemployment", "injury", "maternity"], baseMin: "4552", baseMax: "22761",
    url: "https://rst.hubei.gov.cn/zfxxgk/zc/qtzdgkwj/202610/t20261008_6027858.shtml",
    title: "湖北省 2026 社保年度五险个人缴费基数上下限",
  }],
  福建: [
    { year: 2026, kinds: ["pension"], baseMin: "4579", baseMax: "22893",
      effectiveFrom: "2026-01-01", effectiveTo: "2026-12-31",
      url: "https://app.hrss.xm.gov.cn/jcubing/12333query/file-api/V1/b22ad292-5aa1-45f2-846c-1b42e5ad0993.html",
      title: "福建省 2026 年职工养老缴费基数（厦门人社局转述）" },
    { year: 2026, kinds: ["medical", "maternity"], baseMin: "4579", baseMax: "22893",
      effectiveFrom: "2026-07-01", effectiveTo: "2026-12-31",
      url: "https://app.hrss.xm.gov.cn/jcubing/12333query/file-api/V1/b22ad292-5aa1-45f2-846c-1b42e5ad0993.html",
      title: "福建省 2026 年下半年职工医保及生育缴费基数（厦门人社局转述）" },
  ],
  广西: [{
    year: 2026, kinds: ["pension", "medical", "unemployment"], baseMin: "4204.80", baseMax: "21024",
    url: "https://guangxi.chinatax.gov.cn/zcwj/zxwj/202609/t20260921_440354.html",
    title: "广西 2026 年养老、医保和失业个人缴费基数（需核对具体适用期）",
  }],
};

const huizhouSource = "https://guangdong.chinatax.gov.cn/gdsw/hzsw_gkwj/2026-11/04/content_6b82716639f348da9fb818c20a633c3e.shtml";
const cityBaseReferences: Record<string, ProvinceBaseReference[]> = {
  "广东-广州": [
    { year: 2026, kinds: ["medical", "maternity"], baseMin: "6234", baseMax: "31170",
      effectiveFrom: "2026-01-01", effectiveTo: "2026-12-31",
      url: "https://wx12345.gzonline.gov.cn/km/showMsg?id=BEAFDBCFD",
      title: "广州 2026 年职工医保及生育缴费基数（市政务咨询答复）" },
  ],
  "福建-厦门": [
    { year: 2026, kinds: ["unemployment"], baseMin: "4043", baseMax: "22164",
      effectiveFrom: "2026-07-01", effectiveTo: "2026-09-30",
      url: "https://app.hrss.xm.gov.cn/jcubing/12333query/file-api/V1/b22ad292-5aa1-45f2-846c-1b42e5ad0993.html",
      title: "厦门 2026 年 7–9 月失业保险缴费基数" },
    { year: 2026, kinds: ["unemployment"], baseMin: "4579", baseMax: "22893",
      effectiveFrom: "2026-10-01", effectiveTo: "2026-12-31",
      url: "https://app.hrss.xm.gov.cn/jcubing/12333query/file-api/V1/b22ad292-5aa1-45f2-846c-1b42e5ad0993.html",
      title: "厦门 2026 年 10 月起失业保险缴费基数" },
    { year: 2026, kinds: ["injury"], baseMin: "4414", baseMax: "22070",
      effectiveFrom: "2026-07-01", effectiveTo: "2026-07-31",
      url: "https://app.hrss.xm.gov.cn/jcubing/12333query/file-api/V1/b22ad292-5aa1-45f2-846c-1b42e5ad0993.html",
      title: "厦门 2026 年 7 月工伤保险缴费基数" },
    { year: 2026, kinds: ["injury"], baseMin: "4579", baseMax: "22893",
      effectiveFrom: "2026-08-01", effectiveTo: "2026-12-31",
      url: "https://app.hrss.xm.gov.cn/jcubing/12333query/file-api/V1/b22ad292-5aa1-45f2-846c-1b42e5ad0993.html",
      title: "厦门 2026 年 8 月起工伤保险缴费基数" },
  ],
  "广东-惠州": [
    { year: 2026, kinds: ["pension"], baseMin: "5510", baseMax: "27549",
      effectiveFrom: "2026-01-01", effectiveTo: "2026-06-30", url: huizhouSource, title: "惠州企业职工 2026 年上半年养老缴费基数" },
    { year: 2026, kinds: ["unemployment"], baseMin: "1850", baseMax: "26520",
      effectiveFrom: "2026-01-01", effectiveTo: "2026-06-30", url: huizhouSource, title: "惠州 2026 年上半年失业保险缴费基数" },
    { year: 2026, kinds: ["unemployment"], baseMin: "1850", baseMax: "28710",
      effectiveFrom: "2026-07-01", effectiveTo: "2026-08-31", url: huizhouSource, title: "惠州 2026 年 7–8 月失业保险缴费基数" },
    { year: 2026, kinds: ["unemployment"], baseMin: "2040", baseMax: "28710",
      effectiveFrom: "2026-09-01", effectiveTo: "2026-12-31", url: huizhouSource, title: "惠州 2026 年 9 月起失业保险缴费基数" },
  ],
  "广东-佛山": [
    { year: 2026, kinds: ["medical", "maternity"], baseMin: "4669", baseMax: "9660",
      effectiveFrom: "2026-01-01", effectiveTo: "2026-12-31",
      url: "https://guangdong.chinatax.gov.cn/gdsw/fssw_tzgg/2025-12/26/content_1ef0102803aa439da6549c69b4caa81e.shtml",
      title: "佛山 2026 年度职工医保和生育保险缴费基数" },
    { year: 2026, kinds: ["unemployment"], baseMin: "2300", baseMax: "31395",
      effectiveFrom: "2026-09-01", effectiveTo: "2026-12-31",
      url: "https://guangdong.chinatax.gov.cn/gdsw/fssw_tzgg/2026-08/28/content_61192ec020bf49f4a8957e14b0c79049.shtml",
      title: "佛山 2026 年 9 月起失业保险缴费基数" },
  ],
  "广东-东莞": [
    { year: 2026, kinds: ["medical", "maternity"], baseMin: "4775", baseMax: "27549",
      effectiveFrom: "2026-01-01", effectiveTo: "2026-06-30",
      url: "https://www.dg.gov.cn/ylbzj/gkmlpt/content/4/4481/post_4481571.html",
      title: "东莞 2026 年上半年职工医保和生育保险缴费基数" },
    { year: 2026, kinds: ["medical", "maternity"], baseMin: "4775", baseMax: "27549",
      effectiveFrom: "2026-07-01", effectiveTo: "2026-12-31",
      url: "https://www.dg.gov.cn/zwgk/zfxxgkml/sylbzj/content/post_4553460.html",
      title: "东莞 2026 年下半年职工医保和生育保险缴费基数" },
  ],
};

export function baseReferencesForCity(province: string, city: string): ProvinceBaseReference[] {
  return [...(cityBaseReferences[`${province}-${city}`] ?? []), ...(provinceBaseReferences[province] ?? [])];
}

export function referenceCoversPeriod(reference: ProvinceBaseReference, from: string, to: string): boolean {
  return !!reference.effectiveFrom && !!reference.effectiveTo && !!from && !!to
    && from <= to && from >= reference.effectiveFrom && to <= reference.effectiveTo;
}
