/*
 * What a school book says of the Earth, in ready words (i18n/nano-mind.ts): a small model is wrong too often to be asked. The patterns are
 * looked at in this order, before those of questions.ts.
 */
export const REASONS = [
  ['eclipse', /затмени|тұтыл|eclipse/],
  ['rainbow', /радуг|кемпірқосақ|rainbow/],
  ['dew', /(^| )рос[аыу]( |$)|(^| )ине[йя]( |$)|(^| )шық( |$)|қырау|(^| )dew( |$)|(^| )frost( |$)/],
  ['monsoon', /муссон|monsoon/],
  ['heights', /(гор(ах|ы|е)|тауда|тау бас\S*|mountains?)( |$).*(холод|суық|cold)|(холод|суық|cold)\S* .*(в горах|тауда|mountains)/],
  ['equator', /экватор\S* .*(жар|тепл|ыстық|жылы)|(жар|тепл|ыстық)\S* .*экватор|equator .*(hot|warm)|(hot|warm)\S* .*equator/],
  ['magnet', /магнит|magnet/],
  ['leaves', /листья|листв|жапырақ|(^| )leaves( |$)/],
  ['tornado', /торнадо|смерч|құйын|tornado|twister/],
  ['floats', /(лед|льдин|айсберг|мұз|(^| )ice|iceberg)\S* .*(тон[еу]т|плава|бат|қалқ|жүз|float|sink)/],
  ['deadsea', /мертв\S* мор|өлі теңіз|dead sea/],
  ['aral', /аральск|арал теңіз|aral sea|(^| )арал .*(тарт|кеп|высох)|(высох|высых)\S* арал( |$)/],
  ['baikal', /байкал.*глубок|глубок\S* байкал|ба[йи][кқ]ал.*терең|baikal.*deep/],
  ['antarctic', /антаркти\S* .*(холодн|арктик|суық)|antarctica .*cold/],
  ['smog', /(^| )смог(?!л)|smog/],
  ['warming', /парников|глобальн\S* потеплен|климат\S* (меня|измен)|(меня|измен)\S* климат|жаһандық жылыну|климат\S* .*(өзгер|жылын)|парниктік|greenhouse|global warming|climate chang/],
  ['avalanche', /лавин|қар көшкін|avalanche/],
  ['mudflow', /(^| )сел([ьия]|ей|ем)( |$)|селев|(^| )(сел|көшкін)( |$)|оползн|mudflow|mudslide|landslide|debris flow/],
  ['dust', /пыльн\S* бур|песчан\S* бур|шаңды дауыл|құмды дауыл|dust storm|sandstorm/],
  ['meteor', /падающ\S* звезд|звездопад|метеор|аққан жұлдыз|жұлдыз ағ|meteor|shooting star/],
  ['zones', /часов\S* пояс|сағат\S* белдеу|time zones?/],
  ['polar', /полярн\S* (ноч|день|дн)|белы\S* ноч|полярлық (түн|күн)|ақ түн|polar (night|day)|midnight sun|white nights/],
  ['waves', /(^| )(волн[аы]|толқын\S*|waves?)( |$)/],
  ['drought', /засух|құрғақшыл|drought/],
  ['wildfire', /лесн\S* пожар|гор[ия]т лес|орман .*өрт|wildfire|forest fire|forests? burn/],
  ['caspian', /касп.*(озер|көл|lake)|(озер|көл|lake).*касп|caspian.*lake/],
] as const satisfies readonly (readonly [string, RegExp])[];
/** "The largest ocean": there is one answer, and the data of the map do not have it. */
export const RECORDS = [
  ['r_ocean', /(больш|крупн|үлкен|largest|biggest)\S* (океан|мұхит|ocean)|(океан|мұхит|ocean)\S* .*(больш|үлкен|largest|biggest)/],
  ['r_deep', /(глубок|терең|deepest)\S* (мест|точк|впадин|жер|нүкте|шұңғыма|place|point|part|trench)|марианск|мариана|mariana/],
  ['r_deeplake', /(глубок|терең|deepest)\S* (озер|көл|lake)/],
  ['r_lake', /(больш|крупн|үлкен|largest|biggest)\S* (озер|көл|lake)/],
  ['r_river', /(длинн|ұзын|longest)\S* (рек|өзен|river)/],
  ['r_desert', /(больш|крупн|үлкен|largest|biggest)\S* .*(пустын|шөл|desert)|(пустын|шөл|desert)\S* .*(больш|үлкен|largest|biggest)/],
  ['r_island', /(больш|крупн|үлкен|largest|biggest)\S* (остров|арал|island)/],
  ['r_chain', /(длинн|ұзын|longest)\S* .*(горн|горы|хребет|тау|жота|mountain|range)/],
  ['r_falls', /(высок|биік|highest|tallest)\S* (водопад|сарқырама|waterfall)/],
  ['r_near', /ближ\S* .*солнц|солнц\S* .*ближ|күнге .*жақын|(clos|near)\S* to the sun/],
  ['r_planet', /(больш|крупн|үлкен|largest|biggest)\S* планет|(largest|biggest) planet/],
] as const satisfies readonly (readonly [string, RegExp])[];
export type Told = (typeof REASONS)[number][0] | (typeof RECORDS)[number][0];
