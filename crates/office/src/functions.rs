//! Excel's functions: their names, and how many things each is given. A formula with a function Excel does not have, or
//! one given too little or too much, makes Excel call the whole workbook damaged, so only what stands here is taken.

/// Every function a formula may use, with how many things it is given: `ROUND:2`, from one number to another `IF:2-3`,
/// or that many and more `SUM:1-`.
const KNOWN: &str = "\
ABS:1 ACCRINT:6-8 ACCRINTM:4-5 ACOS:1 ACOSH:1 ACOT:1 ACOTH:1 ADDRESS:2-5 AGGREGATE:3- AMORDEGRC:6-7 \
AMORLINC:6-7 AND:1- ARABIC:1 AREAS:1 ARRAYTOTEXT:1-2 ASC:1 ASIN:1 ASINH:1 ATAN:1 ATAN2:2 ATANH:1 AVEDEV:1- \
AVERAGE:1- AVERAGEA:1- AVERAGEIF:2-3 AVERAGEIFS:3- BAHTTEXT:1 BASE:2-3 BESSELI:2 BESSELJ:2 BESSELK:2 \
BESSELY:2 BETA.DIST:4-6 BETA.INV:3-5 BETADIST:3-5 BETAINV:3-5 BIN2DEC:1 BIN2HEX:1-2 BIN2OCT:1-2 \
BINOM.DIST:4 BINOM.DIST.RANGE:3-4 BINOM.INV:3 BINOMDIST:4 BITAND:2 BITLSHIFT:2 BITOR:2 BITRSHIFT:2 BITXOR:2 \
CEILING:2 CEILING.MATH:1-3 CEILING.PRECISE:1-2 CELL:1-2 CHAR:1 CHIDIST:2 CHIINV:2 CHISQ.DIST:3 \
CHISQ.DIST.RT:2 CHISQ.INV:2 CHISQ.INV.RT:2 CHISQ.TEST:2 CHITEST:2 CHOOSE:2- CLEAN:1 CODE:1 COLUMN:0-1 \
COLUMNS:1 COMBIN:2 COMBINA:2 COMPLEX:2-3 CONCAT:1- CONCATENATE:1- CONFIDENCE:3 CONFIDENCE.NORM:3 \
CONFIDENCE.T:3 CONVERT:3 CORREL:2 COS:1 COSH:1 COT:1 COTH:1 COUNT:1- COUNTA:1- COUNTBLANK:1 COUNTIF:2 \
COUNTIFS:2- COUPDAYBS:3-4 COUPDAYS:3-4 COUPDAYSNC:3-4 COUPNCD:3-4 COUPNUM:3-4 COUPPCD:3-4 COVAR:2 \
COVARIANCE.P:2 COVARIANCE.S:2 CRITBINOM:3 CSC:1 CSCH:1 CUMIPMT:6 CUMPRINC:6 DATE:3 DATEDIF:3 DATEVALUE:1 \
DAVERAGE:3 DAY:1 DAYS:2 DAYS360:2-3 DB:4-5 DBCS:1 DCOUNT:3 DCOUNTA:3 DDB:4-5 DEC2BIN:1-2 DEC2HEX:1-2 \
DEC2OCT:1-2 DECIMAL:2 DEGREES:1 DELTA:1-2 DEVSQ:1- DGET:3 DISC:4-5 DMAX:3 DMIN:3 DOLLAR:1-2 DOLLARDE:2 \
DOLLARFR:2 DPRODUCT:3 DSTDEV:3 DSTDEVP:3 DSUM:3 DURATION:5-6 DVAR:3 DVARP:3 EDATE:2 EFFECT:2 ENCODEURL:1 \
EOMONTH:2 ERF:1-2 ERF.PRECISE:1 ERFC:1 ERFC.PRECISE:1 ERROR.TYPE:1 EUROCONVERT:3-5 EVEN:1 EXACT:2 EXP:1 \
EXPON.DIST:3 EXPONDIST:3 F.DIST:4 F.DIST.RT:3 F.INV:3 F.INV.RT:3 F.TEST:2 FACT:1 FACTDOUBLE:1 FALSE:0 \
FDIST:3 FILTERXML:2 FIND:2-3 FINDB:2-3 FINV:3 FISHER:1 FISHERINV:1 FIXED:1-3 FLOOR:2 FLOOR.MATH:1-3 \
FLOOR.PRECISE:1-2 FORECAST:3 FORECAST.ETS:3-6 FORECAST.ETS.CONFINT:3-7 FORECAST.ETS.SEASONALITY:2-4 \
FORECAST.ETS.STAT:3-6 FORECAST.LINEAR:3 FORMULATEXT:1 FREQUENCY:2 FTEST:2 FV:3-5 FVSCHEDULE:2 GAMMA:1 \
GAMMA.DIST:4 GAMMA.INV:3 GAMMADIST:4 GAMMAINV:3 GAMMALN:1 GAMMALN.PRECISE:1 GAUSS:1 GCD:1- GEOMEAN:1- \
GESTEP:1-2 GETPIVOTDATA:2- GROWTH:1-4 HARMEAN:1- HEX2BIN:1-2 HEX2DEC:1 HEX2OCT:1-2 HLOOKUP:3-4 HOUR:1 \
HYPERLINK:1-2 HYPGEOM.DIST:5 HYPGEOMDIST:4 IF:2-3 IFERROR:2 IFNA:2 IFS:2- IMABS:1 IMAGINARY:1 IMARGUMENT:1 \
IMCONJUGATE:1 IMCOS:1 IMCOSH:1 IMCOT:1 IMCSC:1 IMCSCH:1 IMDIV:2 IMEXP:1 IMLN:1 IMLOG10:1 IMLOG2:1 IMPOWER:2 \
IMPRODUCT:1- IMREAL:1 IMSEC:1 IMSECH:1 IMSIN:1 IMSINH:1 IMSQRT:1 IMSUB:2 IMSUM:1- IMTAN:1 INDEX:2-4 INFO:1 \
INT:1 INTERCEPT:2 INTRATE:4-5 IPMT:4-6 IRR:1-2 ISBLANK:1 ISERR:1 ISERROR:1 ISEVEN:1 ISFORMULA:1 ISLOGICAL:1 \
ISNA:1 ISNONTEXT:1 ISNUMBER:1 ISO.CEILING:1-2 ISODD:1 ISOWEEKNUM:1 ISPMT:4 ISREF:1 ISTEXT:1 KURT:1- LARGE:2 \
LCM:1- LEFT:1-2 LEFTB:1-2 LEN:1 LENB:1 LINEST:1-4 LN:1 LOG:1-2 LOG10:1 LOGEST:1-4 LOGINV:3 LOGNORM.DIST:4 \
LOGNORM.INV:3 LOGNORMDIST:3 LOOKUP:2-3 LOWER:1 MATCH:2-3 MAX:1- MAXA:1- MAXIFS:3- MDETERM:1 MDURATION:5-6 \
MEDIAN:1- MID:3 MIDB:3 MIN:1- MINA:1- MINIFS:3- MINUTE:1 MINVERSE:1 MIRR:3 MMULT:2 MOD:2 MODE:1- \
MODE.SNGL:1- MONTH:1 MROUND:2 MULTINOMIAL:1- N:1 NA:0 NEGBINOM.DIST:4 NEGBINOMDIST:3 NETWORKDAYS:2-3 \
NETWORKDAYS.INTL:2-4 NOMINAL:2 NORM.DIST:4 NORM.INV:3 NORM.S.DIST:2 NORM.S.INV:1 NORMDIST:4 NORMINV:3 \
NORMSDIST:1 NORMSINV:1 NOT:1 NOW:0 NPER:3-5 NPV:2- NUMBERVALUE:1-3 OCT2BIN:1-2 OCT2DEC:1 OCT2HEX:1-2 ODD:1 \
ODDFPRICE:8-9 ODDFYIELD:8-9 ODDLPRICE:7-8 ODDLYIELD:7-8 OFFSET:3-5 OR:1- PDURATION:3 PEARSON:2 PERCENTILE:2 \
PERCENTILE.EXC:2 PERCENTILE.INC:2 PERCENTOF:2 PERCENTRANK:2-3 PERCENTRANK.EXC:2-3 PERCENTRANK.INC:2-3 \
PERMUT:2 PERMUTATIONA:2 PHI:1 PHONETIC:1 PI:0 PMT:3-5 POISSON:3 POISSON.DIST:3 POWER:2 PPMT:4-6 PRICE:6-7 \
PRICEDISC:4-5 PRICEMAT:5-6 PROB:3-4 PRODUCT:1- PROPER:1 PV:3-5 QUARTILE:2 QUARTILE.EXC:2 QUARTILE.INC:2 \
QUOTIENT:2 RADIANS:1 RAND:0 RANDBETWEEN:2 RANK:2-3 RANK.AVG:2-3 RANK.EQ:2-3 RATE:3-6 RECEIVED:4-5 \
REGEXREPLACE:3-5 REGEXTEST:2-3 REPLACE:4 REPLACEB:4 REPT:2 RIGHT:1-2 RIGHTB:1-2 ROMAN:1-2 ROUND:2 \
ROUNDDOWN:2 ROUNDUP:2 ROW:0-1 ROWS:1 RRI:3 RSQ:2 SEARCH:2-3 SEARCHB:2-3 SEC:1 SECH:1 SECOND:1 SERIESSUM:4 \
SHEET:0-1 SHEETS:0-1 SIGN:1 SIN:1 SINH:1 SKEW:1- SKEW.P:1- SLN:3 SLOPE:2 SMALL:2 SQRT:1 SQRTPI:1 \
STANDARDIZE:3 STDEV:1- STDEV.P:1- STDEV.S:1- STDEVA:1- STDEVP:1- STDEVPA:1- STEYX:2 SUBSTITUTE:3-4 \
SUBTOTAL:2- SUM:1- SUMIF:2-3 SUMIFS:3- SUMPRODUCT:1- SUMSQ:1- SUMX2MY2:2 SUMX2PY2:2 SUMXMY2:2 SWITCH:3- \
SYD:4 T:1 T.DIST:3 T.DIST.2T:2 T.DIST.RT:2 T.INV:2 T.INV.2T:2 T.TEST:4 TAN:1 TANH:1 TBILLEQ:3 TBILLPRICE:3 \
TBILLYIELD:3 TDIST:3 TEXT:2 TEXTAFTER:2-6 TEXTBEFORE:2-6 TEXTJOIN:3- TIME:3 TIMEVALUE:1 TINV:2 TODAY:0 \
TRANSPOSE:1 TREND:1-4 TRIM:1 TRIMMEAN:2 TRUE:0 TRUNC:1-2 TTEST:4 TYPE:1 UNICHAR:1 UNICODE:1 UPPER:1 \
USDOLLAR:1-2 VALUE:1 VALUETOTEXT:1-2 VAR:1- VAR.P:1- VAR.S:1- VARA:1- VARP:1- VARPA:1- VDB:5-7 VLOOKUP:3-4 \
WEEKDAY:1-2 WEEKNUM:1-2 WEIBULL:4 WEIBULL.DIST:4 WORKDAY:2-3 WORKDAY.INTL:2-4 XIRR:2-3 XLOOKUP:3-6 \
XMATCH:2-4 XNPV:3 XOR:1- YEAR:1 YEARFRAC:2-3 YIELD:6-7 YIELDDISC:4-5 YIELDMAT:5-6 Z.TEST:2-3 ZTEST:2-3 ";

/// The most things a function is given.
const MOST_GIVEN: usize = 255;

/// The functions newer than the file format, which has them with `_xlfn.` in front: without it Excel shows `#NAME?`.
const NEWER: &str = " ACOT ACOTH AGGREGATE ARABIC ARRAYTOTEXT BASE BETA.DIST BETA.INV BINOM.DIST BINOM.DIST.RANGE BINOM.INV BITAND \
BITLSHIFT BITOR BITRSHIFT BITXOR CEILING.MATH CEILING.PRECISE CHISQ.DIST CHISQ.DIST.RT CHISQ.INV CHISQ.INV.RT CHISQ.TEST \
COMBINA CONCAT CONFIDENCE.NORM CONFIDENCE.T COT COTH COVARIANCE.P COVARIANCE.S CSC CSCH DAYS DECIMAL ENCODEURL ERF.PRECISE \
ERFC.PRECISE EXPON.DIST F.DIST F.DIST.RT F.INV F.INV.RT F.TEST FLOOR.MATH FILTERXML FLOOR.PRECISE FORECAST.ETS FORECAST.ETS.CONFINT FORECAST.ETS.SEASONALITY FORECAST.ETS.STAT FORECAST.LINEAR \
FORMULATEXT GAMMA GAMMA.DIST GAMMA.INV GAMMALN.PRECISE GAUSS HYPGEOM.DIST IMCOSH IMCOT IMCSC IMCSCH IMSEC IMSECH IMSINH IMTAN IFNA IFS ISFORMULA ISOWEEKNUM LOGNORM.DIST \
LOGNORM.INV MAXIFS MINIFS MODE.SNGL NEGBINOM.DIST NORM.DIST NORM.INV NORM.S.DIST NORM.S.INV NUMBERVALUE PDURATION \
PERCENTILE.EXC PERCENTILE.INC PERCENTRANK.EXC PERCENTRANK.INC PERMUTATIONA PHI POISSON.DIST QUARTILE.EXC QUARTILE.INC \
PERCENTOF RANK.AVG RANK.EQ REGEXREPLACE REGEXTEST RRI SEC SECH SHEET SHEETS SKEW.P STDEV.P STDEV.S SWITCH T.DIST T.DIST.2T T.DIST.RT T.INV T.INV.2T \
T.TEST TEXTAFTER TEXTBEFORE TEXTJOIN UNICHAR UNICODE VALUETOTEXT VAR.P VAR.S WEIBULL.DIST XLOOKUP XMATCH XOR Z.TEST ";
/// Those that fill several cells at once or name things of their own: the file needs more for them than is written here.
const MANY: &str = " ANCHORARRAY BYCOL BYROW CHOOSECOLS CHOOSEROWS DROP EXPAND FILTER GROUPBY HSTACK LAMBDA LET MAKEARRAY \
MAP MODE.MULT MUNIT PIVOTBY RANDARRAY REDUCE REGEXEXTRACT SCAN SEQUENCE SINGLE SORT SORTBY TAKE TEXTSPLIT TOCOL TOROW \
TRIMRANGE UNIQUE VSTACK WRAPCOLS WRAPROWS ";
/// Those that read from the web, another file or another program. A person who opens the workbook expects none of it.
const OUTSIDE: &str = " CALL COPILOT CUBEKPIMEMBER CUBEMEMBER CUBEMEMBERPROPERTY CUBERANKEDMEMBER CUBESET CUBESETCOUNT \
CUBEVALUE DDE DETECTLANGUAGE IMAGE IMPORTCSV IMPORTDATA IMPORTFEED IMPORTHTML IMPORTRANGE IMPORTTEXT IMPORTXML INDIRECT PY \
REGISTER.ID RTD SQL.REQUEST STOCKHISTORY TRANSLATE WEBSERVICE ";

/// Those that look through cells and take nothing worked out in their place: which of the things they are given.
const LOOK_THROUGH: &str =
    " AREAS:0 AVERAGEIF:0,2 CELL:1 COLUMN:0 COUNTBLANK:0 COUNTIF:0 FORMULATEXT:0 GETPIVOTDATA:1 \
ISFORMULA:0 OFFSET:0 PHONETIC:0 RANK:1 RANK.AVG:1 RANK.EQ:1 ROW:0 SUMIF:0,2 ";

fn among(list: &str, name: &str) -> bool {
    list.split_ascii_whitespace().any(|n| n == name)
}

/// What stands after `name:` in a list.
fn beside(list: &'static str, name: &str) -> Option<&'static str> {
    list.split_ascii_whitespace()
        .find_map(|n| n.strip_prefix(name)?.strip_prefix(':'))
}

/// A function's name in capitals, without what the file format puts in front of a newer one, however often it stands there.
pub(crate) fn plain_name(name: &str) -> String {
    let name = name.to_ascii_uppercase();
    let mut bare = name.as_str();
    while let Some(rest) = ["_XLFN.", "_XLWS."]
        .iter()
        .find_map(|p| bare.strip_prefix(p))
    {
        bare = rest;
    }
    bare.to_string()
}

/// The name as the file has it.
pub(crate) fn stored_name(name: &str) -> String {
    match among(NEWER, name) {
        true => format!("_xlfn.{name}"),
        false => name.into(),
    }
}

/// Whether a formula may use the function; or why not.
pub(crate) fn may_be_used(name: &str) -> Result<(), String> {
    if among(OUTSIDE, name) {
        return Err(format!(
            "{name} reads from outside the workbook, which a formula here may not"
        ));
    }
    if among(MANY, name) {
        return Err(format!(
            "{name} cannot be used here: give each cell a formula of its own"
        ));
    }
    match beside(KNOWN, name) {
        Some(_) => Ok(()),
        None => Err(format!("Excel has no function {name}")),
    }
}

/// Whether the function `name` may be given so many things; or what is wrong.
pub(crate) fn may_be_given(name: &str, many: usize) -> Result<(), String> {
    let (least, most) = match beside(KNOWN, name) {
        Some(said) => match said.split_once('-') {
            Some((least, most)) => (least.parse().ok(), most.parse().ok()),
            None => (said.parse().ok(), said.parse().ok()),
        },
        None => (None, None),
    };
    let (least, most) = (least.unwrap_or(0), most.unwrap_or(MOST_GIVEN));
    // Cells and what is looked for in them come in twos, some after the cells that are added up.
    let odd = match name {
        "SUMIFS" | "AVERAGEIFS" | "MAXIFS" | "MINIFS" => Some(1),
        "COUNTIFS" | "IFS" => Some(0),
        _ => None,
    };
    let wants = match (least, most) {
        (a, b) if a == b => format!("{a}"),
        (a, MOST_GIVEN) => format!("{a} or more"),
        (a, b) => format!("{a} to {b}"),
    };
    if !(least..=most).contains(&many) {
        return Err(format!("{name} is given {many} things and takes {wants}"));
    }
    if odd.is_some_and(|odd| many % 2 != odd) {
        return Err(format!("{name} is given {many} things: one is missing"));
    }
    Ok(())
}

/// Whether the function takes only cells as the thing `n` (from 0) it is given.
pub(crate) fn takes_cells(name: &str, n: usize) -> bool {
    match name {
        "SUMIFS" | "AVERAGEIFS" | "MAXIFS" | "MINIFS" => n == 0 || n % 2 == 1,
        "COUNTIFS" => n.is_multiple_of(2),
        "SUBTOTAL" => n > 0,
        _ => beside(LOOK_THROUGH, name)
            .is_some_and(|which| which.split(',').any(|w| w.parse() == Ok(n))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_function_stands_in_one_list_and_its_numbers_can_be_read() {
        for one in KNOWN.split_ascii_whitespace() {
            let (name, said) = one.split_once(':').unwrap();
            let read = |n: &str| n.parse::<usize>().unwrap();
            match said.split_once('-') {
                Some((least, "")) => assert!(read(least) >= 1, "{one}"),
                Some((least, most)) => assert!(read(least) < read(most), "{one}"),
                None => assert!(read(said) < 10, "{one}"),
            }
            assert_eq!(may_be_used(name), Ok(()), "{one}");
        }
        for name in NEWER.split_ascii_whitespace() {
            assert_eq!(may_be_used(name), Ok(()), "{name}");
        }
    }

    #[test]
    fn a_function_is_given_as_much_as_it_takes() {
        for (name, many, well) in [
            ("PI", 0, true),
            ("PI", 1, false),
            ("LEFT", 0, false),
            ("VLOOKUP", 1, false),
            ("VLOOKUP", 4, true),
            ("SUM", 255, true),
            ("SUM", 256, false),
            ("SUMIFS", 3, true),
            ("SUMIFS", 4, false),
            ("COUNTIFS", 4, true),
            ("COUNTIFS", 3, false),
        ] {
            assert_eq!(may_be_given(name, many).is_ok(), well, "{name} {many}");
        }
    }
}
