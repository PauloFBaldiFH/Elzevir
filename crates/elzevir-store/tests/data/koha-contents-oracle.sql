-- SPDX-License-Identifier: GPL-3.0-or-later
-- Fictional news recorded from the Koha oracle for docs/specs/interface/news-and-pages.md, section 4:
-- the order Koha::AdditionalContents::search_for_display gives on the OPAC home (anonymous and for a
-- patron of MAIN) and the staff home, with the rows dumped as SQL. Only the news recorded here count.
-- Recorded on the oracle (Koha 26.0505000) on 2026-12-05, inside a transaction undone at the end.
-- opac: e,b,h,i,j,k,a
-- opac MAIN: g,e,b,h,i,j,k,a
-- staff: e,i,f
CREATE TABLE `branches` (`branchcode` varchar(10), `branchname` text);
INSERT INTO `branches` VALUES ('MAIN','Sede');
CREATE TABLE `categories` (`categorycode` varchar(10), `description` text);
INSERT INTO `categories` VALUES ('ADU','Adulto');
CREATE TABLE `borrowers` (`borrowernumber` int, `cardnumber` varchar(32), `surname` text,
  `branchcode` varchar(10), `categorycode` varchar(10));
INSERT INTO `borrowers` VALUES (1,'F0001','Fictícia','MAIN','ADU');
CREATE TABLE `additional_contents` (`id` text, `category` text, `code` text, `location` text, `branchcode` text, `published_on` text, `expirationdate` text, `number` text, `borrowernumber` text);
INSERT INTO `additional_contents` VALUES ('196','news','elzevir-proof-a','opac_only',NULL,'2026-11-25',NULL,NULL,NULL);
INSERT INTO `additional_contents` VALUES ('197','news','elzevir-proof-b','opac_only',NULL,'2026-11-30','2026-12-05','2',NULL);
INSERT INTO `additional_contents` VALUES ('198','news','elzevir-proof-c','opac_only',NULL,'2026-12-06',NULL,NULL,NULL);
INSERT INTO `additional_contents` VALUES ('199','news','elzevir-proof-d','opac_only',NULL,'2026-11-15','2026-12-04','1',NULL);
INSERT INTO `additional_contents` VALUES ('200','news','elzevir-proof-e','staff_and_opac',NULL,'2026-12-02',NULL,'1',NULL);
INSERT INTO `additional_contents` VALUES ('201','news','elzevir-proof-f','staff_only',NULL,'2026-12-03',NULL,NULL,NULL);
INSERT INTO `additional_contents` VALUES ('202','news','elzevir-proof-g','opac_only','MAIN','2026-12-04',NULL,'0',NULL);
INSERT INTO `additional_contents` VALUES ('203','news','elzevir-proof-h','opac_only',NULL,'2026-11-28',NULL,'2',NULL);
INSERT INTO `additional_contents` VALUES ('204','news','elzevir-proof-i','staff_and_opac',NULL,'2026-12-04',NULL,NULL,NULL);
INSERT INTO `additional_contents` VALUES ('205','news','elzevir-proof-j','opac_only',NULL,'2026-12-01',NULL,NULL,NULL);
INSERT INTO `additional_contents` VALUES ('206','news','elzevir-proof-k','opac_only',NULL,'2026-12-01',NULL,NULL,NULL);
CREATE TABLE `additional_contents_localizations` (`id` text, `additional_content_id` text, `title` text, `content` text, `lang` text);
INSERT INTO `additional_contents_localizations` VALUES ('312','196','Horário de verão','<p>Abrimos às <strong>8h</strong> &ndash; veja <a href=\"https://example.org/horario\">o quadro</a>.</p>','default');
INSERT INTO `additional_contents_localizations` VALUES ('313','197','Última semana da exposição','<p>A exposição termina <em>hoje</em>.</p>','default');
INSERT INTO `additional_contents_localizations` VALUES ('314','198','Amanhã','<p>Ainda não publicada.</p>','default');
INSERT INTO `additional_contents_localizations` VALUES ('315','199','Encerrada','<p>Já expirou.</p>','default');
INSERT INTO `additional_contents_localizations` VALUES ('316','200','Novo acervo','<h2>Chegaram livros</h2><ul><li>Romances</li><li>Poesia</li></ul><p><img src=\"data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==\" alt=\"Estante\"></p>','default');
INSERT INTO `additional_contents_localizations` VALUES ('317','201','Reunião da equipe','<p>Sexta, às 14h.</p>','default');
INSERT INTO `additional_contents_localizations` VALUES ('318','202','Só para a sede','<p>Leitores da sede.</p><script>alert(1)</script>','default');
INSERT INTO `additional_contents_localizations` VALUES ('319','203','Clube de leitura','<p>Toda terça.</p>','default');
INSERT INTO `additional_contents_localizations` VALUES ('320','204','Feriado','<p>Fechado no feriado.</p>','default');
INSERT INTO `additional_contents_localizations` VALUES ('321','205','Mesmo dia','<p>Mesma data de outra.</p>','default');
INSERT INTO `additional_contents_localizations` VALUES ('322','206','Mesmo dia, depois','<p>Criada depois.</p>','default');
